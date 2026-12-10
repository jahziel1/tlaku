//! Transporte HTTP local, opcional (`tlaku mcp --http`). Apagado por omisión: sin la opción todo
//! sigue por stdio.
//!
//! Seguridad (plan, sección 1.7):
//! - **Solo loopback.** [`parse_http_addr`] rechaza cualquier dirección que no sea 127.0.0.1 o
//!   ::1; no hay opción para abrirlo a la red.
//! - **Token.** Al arrancar se genera uno aleatorio de 32 bytes (hex), o se toma de
//!   `TLAKU_MCP_TOKEN` (mínimo 32 caracteres). Cada petición exige `Authorization: Bearer <token>`,
//!   comparado en tiempo constante; si falta o es otro, 401. El token nunca va en una URL.
//! - **DNS rebinding.** `Host` debe ser `127.0.0.1:<puerto>`, `localhost:<puerto>` o
//!   `[::1]:<puerto>`; si viene `Origin`, debe ser `http://` con un host de loopback. Si no, 403.
//! - **Límites.** Cuerpo de 32 MiB como máximo y sin CORS (no se emite ninguna cabecera CORS).
//! - La URL y el token se imprimen por **stderr** ([`run_http`]), nunca por stdout.
//!
//! Estado: el mismo [`TlakuServer`] (mismas carpetas permitidas, mismas herramientas y mismo modo
//! en vivo) atiende todas las sesiones y comparte su espacio de documentos. Con el protocolo
//! 2026-07-28 `rmcp` no tiene sesiones (cada petición es independiente), así que un estado por
//! sesión perdería los documentos entre dos llamadas.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;

use crate::config::Config;
use crate::server::TlakuServer;

/// Puerto por omisión de `--http` sin dirección.
pub const DEFAULT_HTTP_PORT: u16 = 47900;
/// Variable de entorno con un token fijo (para configurar el cliente una sola vez).
pub const TOKEN_ENV: &str = "TLAKU_MCP_TOKEN";
/// Largo mínimo de un token fijo, en caracteres.
pub const MIN_TOKEN_CHARS: usize = 32;
/// Tope del cuerpo de una petición (cabe una imagen grande en base64).
pub const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
/// Ruta del servidor MCP.
pub const MCP_PATH: &str = "/mcp";

/// Cómo escucha el transporte HTTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpOptions {
    /// Dirección de escucha; siempre de loopback (ver [`parse_http_addr`]).
    pub addr: SocketAddr,
    /// Token fijo (de `TLAKU_MCP_TOKEN`); sin él se genera uno nuevo en cada arranque.
    pub token: Option<String>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), DEFAULT_HTTP_PORT),
            token: None,
        }
    }
}

/// Analiza la dirección de `--http`: `127.0.0.1:PUERTO`, `[::1]:PUERTO`, `localhost:PUERTO` o solo
/// `PUERTO`. Todo lo que no sea loopback se rechaza con un mensaje claro.
pub fn parse_http_addr(text: &str) -> Result<SocketAddr, String> {
    let text = text.trim();
    let bad = || {
        format!(
            "--http: «{text}» no es una dirección válida; usa 127.0.0.1:{DEFAULT_HTTP_PORT} \
             (o [::1]:{DEFAULT_HTTP_PORT})"
        )
    };
    let addr = if let Ok(port) = text.parse::<u16>() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    } else if let Some(port) = text.strip_prefix("localhost:") {
        let port: u16 = port.parse().map_err(|_| bad())?;
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    } else {
        text.parse::<SocketAddr>().map_err(|_| bad())?
    };
    if !addr.ip().is_loopback() {
        return Err(format!(
            "--http solo admite direcciones de este equipo (127.0.0.1 o ::1); «{addr}» abriría el \
             servidor a la red, y eso no se permite"
        ));
    }
    Ok(addr)
}

/// Un token fijo debe tener al menos [`MIN_TOKEN_CHARS`] caracteres y ser ASCII visible (va en una
/// cabecera).
pub fn validate_token(token: &str) -> Result<(), String> {
    if token.chars().count() < MIN_TOKEN_CHARS {
        return Err(format!(
            "{TOKEN_ENV} es demasiado corto: necesita al menos {MIN_TOKEN_CHARS} caracteres"
        ));
    }
    if !token.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err(format!(
            "{TOKEN_ENV} solo puede llevar caracteres ASCII visibles, sin espacios"
        ));
    }
    Ok(())
}

/// Lee `TLAKU_MCP_TOKEN` (si existe) y lo valida.
pub fn token_from_env() -> Result<Option<String>, String> {
    match std::env::var(TOKEN_ENV) {
        Ok(t) => validate_token(&t).map(|()| Some(t)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(format!("{TOKEN_ENV} no es texto válido")),
    }
}

/// 32 bytes aleatorios del sistema, en hexadecimal.
fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| format!("el sistema no dio números aleatorios: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Igualdad sin atajos: tarda lo mismo aunque difieran en el primer byte.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for (i, expected) in b.iter().enumerate() {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ expected);
    }
    diff == 0
}

struct Guard {
    token: String,
    port: u16,
}

fn is_loopback_name(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

impl Guard {
    /// `Host` exacto (con el puerto del servidor).
    fn host_ok(&self, headers: &HeaderMap) -> bool {
        let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
            return false;
        };
        let Some((name, port)) = host.rsplit_once(':') else {
            return false;
        };
        port.parse::<u16>() == Ok(self.port)
            && matches!(
                name.to_ascii_lowercase().as_str(),
                "127.0.0.1" | "localhost" | "[::1]"
            )
    }

    /// Sin `Origin` pasa (clientes que no son un navegador); con `Origin`, solo `http://` y de
    /// loopback.
    fn origin_ok(&self, headers: &HeaderMap) -> bool {
        let Some(value) = headers.get(header::ORIGIN) else {
            return true;
        };
        let Some(origin) = value.to_str().ok().and_then(|o| o.strip_prefix("http://")) else {
            return false;
        };
        let authority = origin.trim_end_matches('/');
        if authority.contains('/') {
            return false;
        }
        let name = match authority.rsplit_once(':') {
            Some((n, p)) if p.parse::<u16>().is_ok() => n,
            _ => authority,
        };
        is_loopback_name(name)
    }

    fn token_ok(&self, headers: &HeaderMap) -> bool {
        let Some(value) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        else {
            return false;
        };
        let Some((scheme, token)) = value.split_once(' ') else {
            return false;
        };
        scheme.eq_ignore_ascii_case("bearer")
            && constant_time_eq(token.trim().as_bytes(), self.token.as_bytes())
    }
}

async fn guard(State(g): State<Arc<Guard>>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    if !g.host_ok(headers) || !g.origin_ok(headers) {
        return (
            StatusCode::FORBIDDEN,
            "Forbidden: this server only answers to localhost (Host / Origin not allowed)",
        )
            .into_response();
    }
    if !g.token_ok(headers) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "Unauthorized: send the token as 'Authorization: Bearer <token>'",
        )
            .into_response();
    }
    next.run(req).await
}

/// Servidor HTTP ya enlazado a su puerto, listo para atender con [`HttpServer::serve`].
pub struct HttpServer {
    listener: TcpListener,
    router: Router,
    addr: SocketAddr,
    token: String,
    token_is_fixed: bool,
}

/// Enlaza el puerto y arma el servicio con un [`TlakuServer`] ya creado (las pruebas le ponen un
/// puente falso). Con el puerto 0 el sistema elige uno libre: míralo en [`HttpServer::addr`].
pub async fn bind_http_server(
    server: TlakuServer,
    opts: HttpOptions,
) -> Result<HttpServer, String> {
    if !opts.addr.ip().is_loopback() {
        return Err(parse_http_addr(&opts.addr.to_string()).unwrap_err());
    }
    let (token, token_is_fixed) = match opts.token {
        Some(t) => {
            validate_token(&t)?;
            (t, true)
        }
        None => (generate_token()?, false),
    };
    let listener = TcpListener::bind(opts.addr)
        .await
        .map_err(|e| format!("no se pudo abrir {}: {e}", opts.addr))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("no se pudo leer la dirección: {e}"))?;
    let port = addr.port();

    // Defensa en profundidad: `rmcp` valida también `Host` y `Origin` con el puerto real.
    let hosts = [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ];
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(hosts)
        .with_allowed_origins(["http://127.0.0.1:*", "http://localhost:*", "http://[::1]:*"])
        .with_max_request_body_bytes(MAX_BODY_BYTES);
    let service: StreamableHttpService<TlakuServer, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(server.clone()), Arc::default(), config);

    let guard_state = Arc::new(Guard {
        token: token.clone(),
        port,
    });
    let router = Router::new()
        .route_service(MCP_PATH, service)
        .layer(middleware::from_fn_with_state(guard_state, guard));
    Ok(HttpServer {
        listener,
        router,
        addr,
        token,
        token_is_fixed,
    })
}

/// Como [`bind_http_server`], creando el servidor con `config`.
pub async fn bind_http(config: Config, opts: HttpOptions) -> Result<HttpServer, String> {
    bind_http_server(TlakuServer::new(config)?, opts).await
}

impl HttpServer {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Dirección del servidor MCP (sin el token).
    pub fn url(&self) -> String {
        format!("http://{}{MCP_PATH}", self.addr)
    }

    /// Instrucciones para el usuario (van a stderr). Con un token fijo no se repite el token.
    pub fn instructions(&self) -> String {
        let url = self.url();
        let shown = if self.token_is_fixed {
            format!("el valor de {TOKEN_ENV}")
        } else {
            self.token.clone()
        };
        let header_value = if self.token_is_fixed {
            format!("${TOKEN_ENV}")
        } else {
            self.token.clone()
        };
        format!(
            "tlaku mcp: servidor HTTP local en {url}\n\
             \n\
             \x20 Solo responde en este equipo y exige el token en cada petición. No lo compartas.\n\
             \x20 Token: {shown}\n\
             \n\
             Configura el cliente:\n\
             \x20 Claude Code:  claude mcp add --transport http tlaku {url} --header \"Authorization: Bearer {header_value}\"\n\
             \x20 VS Code / Cursor: un servidor de tipo http con la URL {url} y la cabecera\n\
             \x20                   Authorization: Bearer {header_value}\n\
             \n\
             Ctrl+C para cerrar."
        )
    }

    /// Atiende hasta que el proceso se cierre (Ctrl+C) o falle el socket.
    pub async fn serve(self) -> Result<(), String> {
        axum::serve(self.listener, self.router)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
            .map_err(|e| format!("el servidor HTTP se detuvo con un error: {e}"))
    }
}

/// Arranca el servidor MCP por HTTP local y no vuelve hasta que se cierre. Imprime la URL y el
/// token por stderr; stdout no se toca.
pub async fn serve_http(config: Config, opts: HttpOptions) -> Result<(), String> {
    let server = bind_http(config, opts).await?;
    eprintln!("{}", server.instructions());
    server.serve().await
}

/// Como [`serve_http`], creando el motor asíncrono: para quien no usa `tokio` (el CLI).
pub fn run_http(config: Config, opts: HttpOptions) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("could not start the async runtime: {e}"))?;
    rt.block_on(serve_http(config, opts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direcciones_de_loopback_si_y_el_resto_no() {
        assert_eq!(
            parse_http_addr("127.0.0.1:1234").unwrap(),
            "127.0.0.1:1234".parse().unwrap()
        );
        assert_eq!(
            parse_http_addr("[::1]:99").unwrap(),
            "[::1]:99".parse().unwrap()
        );
        assert_eq!(
            parse_http_addr("localhost:5").unwrap(),
            "127.0.0.1:5".parse().unwrap()
        );
        assert_eq!(
            parse_http_addr("8080").unwrap(),
            "127.0.0.1:8080".parse().unwrap()
        );
        for malo in [
            "0.0.0.0:1234",
            "192.168.1.5:1234",
            "[::]:1234",
            "10.0.0.1:80",
        ] {
            let e = parse_http_addr(malo).unwrap_err();
            assert!(e.contains("no se permite"), "{malo}: {e}");
        }
        for malo in [
            "",
            "ejemplo.com:80",
            "127.0.0.1",
            "127.0.0.1:99999",
            "localhost:x",
        ] {
            assert!(parse_http_addr(malo).is_err(), "{malo}");
        }
    }

    #[test]
    fn el_token_fijo_pide_largo_y_ascii() {
        assert!(
            validate_token(&"a".repeat(31))
                .unwrap_err()
                .contains("corto")
        );
        assert!(validate_token(&"a".repeat(32)).is_ok());
        assert!(validate_token(&format!("{} {}", "a".repeat(20), "b".repeat(20))).is_err());
        assert!(validate_token(&"é".repeat(40)).is_err());
    }

    #[test]
    fn token_generado_es_hex_de_64_y_distinto() {
        let a = generate_token().unwrap();
        let b = generate_token().unwrap();
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn comparacion_de_tokens() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"abcd", b"abc"));
        assert!(!constant_time_eq(b"", b"abc"));
    }
}
