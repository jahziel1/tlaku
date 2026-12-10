//! Guardar y cargar la raíz (sección 4.1 del diseño).
//!
//! La carpeta la **recibe quien llama** (en la app será `<app_local_data_dir>/design_remote/tls/`;
//! las pruebas usan una temporal). Contiene `root.key.pem` (PKCS#8), `root.crt.pem` y `root.crt.der`.
//! Carpeta `0700` y archivos `0600` en Unix; en Windows se confía en la ACL del perfil. Cada archivo
//! se escribe de forma atómica: a un temporal en la misma carpeta y luego se renombra.

use super::TlsError;
use super::ca::{RootCa, cert_has_public_key, pem_decode};
use rcgen::KeyPair;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use time::OffsetDateTime;

const KEY_FILE: &str = "root.key.pem";
const CRT_PEM_FILE: &str = "root.crt.pem";
const CRT_DER_FILE: &str = "root.crt.der";
/// Marca de que una tablet ya abrió una sesión HTTPS con esta raíz (T3-3). Se borra al crear otra raíz.
const TRUSTED_FILE: &str = "tablet-trusted";

/// De dónde salió la raíz que devolvió [`RootStore::load_or_create`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootOrigin {
    /// Estaba guardada y es coherente.
    Existing,
    /// Primera vez: no había nada y se creó una.
    Created,
    /// Había restos pero la clave faltaba, no se podía leer o no correspondía al certificado: se creó
    /// una **nueva**. La vieja queda inútil en las tablets; hay que avisar al usuario («El certificado
    /// cambió: instala el nuevo en cada tablet»).
    Replaced,
    /// Faltaba solo el certificado y se firmó otro con la misma clave y el mismo nombre. Las tablets
    /// que ya confían en la raíz siguen confiando (la clave y el nombre no cambian), pero la huella
    /// del archivo es otra porque la firma ECDSA es aleatoria.
    CertRebuilt,
}

impl RootOrigin {
    /// ¿Hay que avisar de que las tablets deben instalar el certificado de nuevo?
    pub fn tablets_must_reinstall(self) -> bool {
        self == RootOrigin::Replaced
    }
}

/// La raíz y de dónde salió.
pub struct LoadedRoot {
    pub root: RootCa,
    pub origin: RootOrigin,
}

/// Carpeta donde vive la raíz.
pub struct RootStore {
    dir: PathBuf,
}

impl RootStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Carga la raíz guardada o crea una. `pc_name` solo da el nombre legible de la raíz nueva.
    ///
    /// - Clave y certificado coherentes: [`RootOrigin::Existing`].
    /// - Nada de nada: crea una ([`RootOrigin::Created`]).
    /// - Clave ausente, ilegible o que no corresponde al certificado: crea una **nueva**
    ///   ([`RootOrigin::Replaced`]).
    /// - Falta solo el certificado (los dos archivos): lo reconstruye ([`RootOrigin::CertRebuilt`]).
    ///   Si falta uno de los dos formatos, se restaura desde el otro **tal cual** (misma huella).
    pub fn load_or_create(
        &self,
        pc_name: &str,
        now: OffsetDateTime,
    ) -> Result<LoadedRoot, TlsError> {
        let key_text = read_opt(&self.dir.join(KEY_FILE))?;
        let der = read_opt_bytes(&self.dir.join(CRT_DER_FILE))?;
        let pem = read_opt(&self.dir.join(CRT_PEM_FILE))?;
        let pem_der = pem.as_deref().and_then(|p| pem_decode("CERTIFICATE", p));
        let anything = key_text.is_some() || der.is_some() || pem.is_some();

        let key = key_text.as_deref().and_then(|t| KeyPair::from_pem(t).ok());
        let Some(key) = key else {
            let origin = if anything {
                RootOrigin::Replaced
            } else {
                RootOrigin::Created
            };
            return Ok(LoadedRoot {
                root: self.create(pc_name, now)?,
                origin,
            });
        };

        let has_cert_files = der.is_some() || pem.is_some();
        if !has_cert_files {
            let root = RootCa::from_key(pc_name, key, now)?;
            self.save_cert(&root)?;
            return Ok(LoadedRoot {
                root,
                origin: RootOrigin::CertRebuilt,
            });
        }

        // Primer certificado (DER y luego PEM) que lleve la clave pública de la clave.
        let matching = [der.as_ref(), pem_der.as_ref()]
            .into_iter()
            .flatten()
            .find(|cert| cert_has_public_key(cert, &key))
            .cloned();
        let Some(cert) = matching else {
            // Hay certificado pero no es el de esta clave.
            return Ok(LoadedRoot {
                root: self.create(pc_name, now)?,
                origin: RootOrigin::Replaced,
            });
        };
        let root = RootCa::from_stored(pc_name, key, cert).ok_or_else(|| {
            TlsError::Cert("el certificado dejó de corresponder a la clave".into())
        })?;
        // Restaura el formato que falte o que difiera, con los mismos bytes.
        if der.as_deref() != Some(root.cert_der()) {
            write_atomic(&self.dir, CRT_DER_FILE, root.cert_der())?;
        }
        if pem_der.as_deref() != Some(root.cert_der()) {
            write_atomic(&self.dir, CRT_PEM_FILE, root.cert_pem().as_bytes())?;
        }
        Ok(LoadedRoot {
            root,
            origin: RootOrigin::Existing,
        })
    }

    /// Descarta la raíz y crea otra (botón «Regenerar»). Las tablets deben instalar la nueva.
    pub fn regenerate(&self, pc_name: &str, now: OffsetDateTime) -> Result<RootCa, TlsError> {
        self.create(pc_name, now)
    }

    /// Raíz nueva, guardada completa. Borra la marca «una tablet ya confía»: era de la raíz anterior.
    fn create(&self, pc_name: &str, now: OffsetDateTime) -> Result<RootCa, TlsError> {
        let root = RootCa::generate(pc_name, now)?;
        ensure_dir(&self.dir)?;
        match fs::remove_file(self.dir.join(TRUSTED_FILE)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        write_atomic(&self.dir, KEY_FILE, root.key_pem().as_bytes())?;
        self.save_cert(&root)?;
        Ok(root)
    }

    fn save_cert(&self, root: &RootCa) -> Result<(), TlsError> {
        ensure_dir(&self.dir)?;
        write_atomic(&self.dir, CRT_DER_FILE, root.cert_der())?;
        write_atomic(&self.dir, CRT_PEM_FILE, root.cert_pem().as_bytes())?;
        Ok(())
    }
}

/// Lee un archivo de texto; `None` si no existe.
fn read_opt(path: &Path) -> Result<Option<String>, TlsError> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        // Contenido que no es UTF-8: está dañado, se trata como ilegible (no como un error de disco).
        Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok(Some(String::new())),
        Err(e) => Err(e.into()),
    }
}

/// Lee un archivo binario; `None` si no existe.
fn read_opt_bytes(path: &Path) -> Result<Option<Vec<u8>>, TlsError> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Crea la carpeta con `0700` en Unix (y la corrige si ya existía con otros permisos).
fn ensure_dir(dir: &Path) -> Result<(), TlsError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)?;
    Ok(())
}

/// Escritura atómica: temporal en la misma carpeta (con `0600` desde que nace) y renombrar.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), TlsError> {
    let tmp = dir.join(format!(".{name}.tmp"));
    let target = dir.join(name);
    let result = (|| -> io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Si el temporal quedó de antes con otros permisos, `mode` no los cambia.
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

/// «Una tablet ya abrió una sesión HTTPS con esta raíz»: sirve para plegar el paso de instalar el
/// certificado en el diálogo. Vive en memoria y, si se creó con [`TrustedOnce::load`], también en un archivo
/// pequeño junto a la raíz (sobrevive a reiniciar la app; [`RootStore`] lo borra al crear otra raíz).
pub struct TrustedOnce {
    flag: AtomicBool,
    dir: Option<PathBuf>,
}

impl TrustedOnce {
    /// Solo en memoria (pruebas del servidor sin carpeta).
    pub fn in_memory() -> Self {
        Self {
            flag: AtomicBool::new(false),
            dir: None,
        }
    }

    /// Lee la marca de la carpeta de la raíz.
    pub fn load(dir: &Path) -> Self {
        Self {
            flag: AtomicBool::new(dir.join(TRUSTED_FILE).is_file()),
            dir: Some(dir.to_path_buf()),
        }
    }

    pub fn get(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// Anota la primera sesión HTTPS exitosa. Escribir el archivo es de mejor esfuerzo: si falla, la marca
    /// vale hasta que se apague el servidor.
    pub fn mark(&self) {
        if self.flag.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(dir) = &self.dir {
            let _ = ensure_dir(dir).and_then(|()| write_atomic(dir, TRUSTED_FILE, b"1"));
        }
    }
}
