//! Lo que el servidor HTTPS necesita de la autoridad (fase T3-2): la hoja que se sirve (intercambiable
//! en caliente), la configuración de `rustls` y la renovación. Diseño: `docs/diseno-tablet-t3.md`, 4.2 y 4.3.
//!
//! - [`LeafResolver`]: sirve **la hoja actual**; [`LeafResolver::set`] la cambia sin cortar las
//!   conexiones abiertas (ya terminaron su apretón con la hoja vieja; solo las nuevas ven la nueva).
//! - [`TlsConfig`]: lo que recibe `Server::start` para encender HTTPS.
//! - [`refresh`] y [`Renewer`]: firman una hoja nueva cuando hace falta (al encender, cada hora o si la IP
//!   dejó de estar en el SAN).
//! - [`TlsRejects`]: cuenta los apretones que la tablet rechazó por no confiar en la raíz.

use super::TlsError;
use super::ca::{Leaf, RootCa};
use super::store::TrustedOnce;
use crate::remote::net::{LocalAddr, is_lan_v4};
use rustls::ServerConfig;
use rustls::crypto::ring as provider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use time::OffsetDateTime;

/// Cada cuánto el servidor revisa si la hoja necesita renovarse.
pub const RENEW_CHECK_EVERY: Duration = Duration::from_secs(3600);

/// La hoja que se sirve y su versión lista para `rustls`.
struct Current {
    key: Arc<CertifiedKey>,
    leaf: Leaf,
}

fn certified(leaf: &Leaf) -> Result<Arc<CertifiedKey>, TlsError> {
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf.key_der.clone()));
    let signing = provider::sign::any_ecdsa_type(&key)
        .map_err(|e| TlsError::Cert(format!("clave de la hoja: {e}")))?;
    Ok(Arc::new(CertifiedKey::new(
        vec![CertificateDer::from(leaf.cert_der.clone())],
        signing,
    )))
}

/// Sirve la hoja vigente a cada apretón de manos. Cambiarla es atómico: cada conexión nueva toma una
/// hoja completa (certificado y clave a la vez), nunca una mezcla.
pub struct LeafResolver {
    current: RwLock<Current>,
}

impl std::fmt::Debug for LeafResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeafResolver").finish_non_exhaustive()
    }
}

impl LeafResolver {
    pub fn new(leaf: Leaf) -> Result<Arc<Self>, TlsError> {
        let key = certified(&leaf)?;
        Ok(Arc::new(Self {
            current: RwLock::new(Current { key, leaf }),
        }))
    }

    /// Cambia la hoja que se sirve a las conexiones **nuevas**.
    pub fn set(&self, leaf: Leaf) -> Result<(), TlsError> {
        let key = certified(&leaf)?;
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = Current { key, leaf };
        Ok(())
    }

    /// La hoja vigente (sin su clave expuesta más allá de la copia en memoria).
    pub fn leaf(&self) -> Leaf {
        self.current
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .leaf
            .clone()
    }
}

impl ResolvesServerCert for LeafResolver {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(
            self.current
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .key
                .clone(),
        )
    }
}

/// Lo que `Server::start` necesita para servir HTTPS.
#[derive(Clone)]
pub struct TlsConfig {
    pub resolver: Arc<LeafResolver>,
    /// Apretones rechazados por la tablet (se llena sola mientras el servidor corre).
    pub rejects: Arc<TlsRejects>,
    /// Una tablet ya abrió una sesión HTTPS (T3-3); el servidor la marca al abrir un WebSocket emparejado.
    pub trusted: Arc<TrustedOnce>,
}

impl TlsConfig {
    pub fn new(resolver: Arc<LeafResolver>) -> Self {
        Self {
            resolver,
            rejects: Arc::new(TlsRejects::default()),
            trusted: Arc::new(TrustedOnce::in_memory()),
        }
    }

    /// Con la marca guardada en disco (la carpeta de la raíz).
    pub fn with_trusted(mut self, trusted: Arc<TrustedOnce>) -> Self {
        self.trusted = trusted;
        self
    }

    /// Configuración de `rustls`: TLS 1.3 y 1.2, **solo ALPN `http/1.1`** (el WebSocket de `axum` es
    /// HTTP/1.1: sin esto un cliente podría negociar `h2`), sin certificado de cliente.
    pub fn server_config(&self) -> Result<Arc<ServerConfig>, TlsError> {
        // `ring` no trae criptografía poscuántica y `rustls` marca su proveedor como obsoleto por eso; es
        // el mismo proveedor que ya usa el resto de la app (`community_catalog.rs`) y el que pide la
        // licencia del árbol (sin `aws-lc-rs`).
        #[allow(deprecated)]
        let provider = Arc::new(provider::default_provider());
        let mut cfg = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .map_err(|e| TlsError::Cert(format!("versiones de TLS: {e}")))?
            .with_no_client_auth()
            .with_cert_resolver(self.resolver.clone());
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(cfg))
    }
}

/// Apretones TLS que la tablet cortó porque **no confía** en el certificado (alerta `certificate unknown`,
/// `unknown ca` o `bad certificate`). Sirve para avisar «una tablet intentó abrir y aún no confía».
#[derive(Default)]
pub struct TlsRejects {
    count: AtomicU64,
    last: Mutex<Option<IpAddr>>,
}

impl TlsRejects {
    /// Cuántos van desde que arrancó el servidor.
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::SeqCst)
    }

    /// La dirección del último.
    pub fn last_peer(&self) -> Option<IpAddr> {
        *self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Anota el error de un apretón fallido si fue un rechazo por falta de confianza.
    pub(crate) fn note(&self, peer: Option<IpAddr>, err: &std::io::Error) {
        if !is_distrust(err) {
            return;
        }
        self.count.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = peer;
    }
}

/// ¿El error es la alerta con la que un cliente dice «no confío en este certificado»?
pub(crate) fn is_distrust(err: &std::io::Error) -> bool {
    use rustls::AlertDescription::{BadCertificate, CertificateUnknown, UnknownCA};
    // `io::Error::source()` salta el error interno: hay que mirar `get_ref()` y bajar desde ahí.
    let mut source: Option<&(dyn std::error::Error + 'static)> = err.get_ref().map(|e| e as _);
    while let Some(e) = source {
        if let Some(rustls::Error::AlertReceived(a)) = e.downcast_ref::<rustls::Error>() {
            return matches!(a, CertificateUnknown | UnknownCA | BadCertificate);
        }
        source = e.source();
    }
    false
}

/// IP que debe cubrir la hoja: las privadas de la PC y siempre la de escucha.
pub fn leaf_ips(addrs: &[LocalAddr], listening: Ipv4Addr) -> Vec<Ipv4Addr> {
    let mut ips: Vec<Ipv4Addr> = addrs
        .iter()
        .filter_map(|a| a.ip.parse::<Ipv4Addr>().ok())
        .filter(|ip| is_lan_v4(*ip))
        .collect();
    if !ips.contains(&listening) {
        ips.insert(0, listening);
    }
    ips.sort();
    ips.dedup();
    ips
}

/// Firma la hoja de la primera vez.
pub fn first_leaf(
    root: &RootCa,
    addrs: &[LocalAddr],
    listening: Ipv4Addr,
    now: OffsetDateTime,
) -> Result<Leaf, TlsError> {
    root.issue_leaf(&leaf_ips(addrs, listening), now)
}

/// Si la hoja vigente necesita renovarse (poca vida o la IP ya no está), firma otra y la cambia en
/// caliente. `true` si cambió.
pub fn refresh(
    resolver: &LeafResolver,
    root: &RootCa,
    addrs: &[LocalAddr],
    listening: Ipv4Addr,
    now: OffsetDateTime,
) -> Result<bool, TlsError> {
    if !resolver.leaf().needs_renewal(now, listening) {
        return Ok(false);
    }
    resolver.set(first_leaf(root, addrs, listening, now)?)?;
    Ok(true)
}

/// Hilo que revisa cada cierto tiempo si hay que renovar la hoja. Soltarlo lo detiene.
pub struct Renewer {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Renewer {
    /// `addrs` da las direcciones de la PC en cada revisión (en la app, `net::local_addrs`).
    pub fn start(
        resolver: Arc<LeafResolver>,
        root: Arc<RootCa>,
        listening: Ipv4Addr,
        every: Duration,
        addrs: fn() -> Vec<LocalAddr>,
    ) -> std::io::Result<Self> {
        let (stop, stopped) = mpsc::channel::<()>();
        let thread = thread::Builder::new()
            .name("tlaku-design-tls-renew".into())
            .spawn(move || {
                // Sale al soltar el emisor (`Disconnected`) y también si llega un mensaje.
                while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(every) {
                    // Un fallo al renovar no apaga el servidor: la hoja vigente sigue sirviendo y se
                    // reintenta en la próxima revisión.
                    let _ = refresh(
                        &resolver,
                        &root,
                        &addrs(),
                        listening,
                        OffsetDateTime::now_utc(),
                    );
                }
            })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for Renewer {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
