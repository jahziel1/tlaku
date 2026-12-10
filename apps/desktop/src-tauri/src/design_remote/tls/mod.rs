//! Autoridad de certificados propia de la tablet (fase T3-1 del plan de HTTPS).
//!
//! Cada instalación crea **su propia raíz** (ECDSA P-256, 5 años) cuyas `nameConstraints` críticas
//! solo permiten IP de la red local y un nombre que no puede existir; con ella firma hojas de 30
//! días por IP. La clave de la raíz vive en una carpeta local con permisos estrictos y la hoja solo
//! en memoria. Diseño y riesgos: `docs/diseno-tablet-t3.md` (secciones 4.1, 4.2 y 5).
//!
//! - [`ca`]: la raíz, las restricciones, las hojas y la huella. Puro: el tiempo entra como parámetro.
//! - [`store`]: guardar, cargar y regenerar la raíz en una carpeta que recibe quien llama.
//!
//! - [`serve`]: lo que el servidor HTTPS usa de ellas (T3-2): hoja intercambiable en caliente,
//!   configuración de `rustls`, renovación y cuenta de apretones rechazados.

pub mod ca;
pub mod serve;
pub mod store;

#[cfg(test)]
mod tests;

use std::fmt;

/// Fallo al crear, firmar o guardar certificados.
#[derive(Debug)]
pub enum TlsError {
    /// `rcgen` rechazó los parámetros o no pudo firmar.
    Cert(String),
    /// Error de disco.
    Io(std::io::Error),
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TlsError::Cert(e) => write!(f, "certificado: {e}"),
            TlsError::Io(e) => write!(f, "disco: {e}"),
        }
    }
}

impl std::error::Error for TlsError {}

impl From<rcgen::Error> for TlsError {
    fn from(e: rcgen::Error) -> Self {
        TlsError::Cert(e.to_string())
    }
}

impl From<std::io::Error> for TlsError {
    fn from(e: std::io::Error) -> Self {
        TlsError::Io(e)
    }
}
