//! Firma del catálogo de la comunidad (formato minisign, Ed25519).
//!
//! CI firma los bytes exactos de `catalog/v1/index.json` y publica la firma al lado
//! (`index.json.sig`). La app la comprueba **antes** de validar, mostrar o guardar el catálogo.
//!
//! **Periodo de transición, explícito:** la clave pública vive en `src-tauri/catalog.pub`. Mientras
//! ese archivo no tenga clave (hoy), no hay con qué verificar y el catálogo se acepta sin firma,
//! como hasta ahora (igual pasa por la validación de esquema y rangos). En cuanto se pone la clave,
//! la firma es **obligatoria**: sin firma, con firma mala, de otra clave o con el catálogo alterado,
//! el catálogo no se usa y se conserva la última copia buena. Así la app que trae la clave nunca
//! queda con un catálogo sin autenticar, y las versiones anteriores siguen funcionando porque la
//! firma es un archivo más.
//!
//! La clave privada nunca está en el repositorio: CI la lee del secreto `CATALOG_SIGNING_KEY`
//! (`pages.yml`; procedimiento en `docs/publicar.md`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

/// Clave pública incrustada (puede estar vacía: ver el comentario del módulo).
pub const CATALOG_PUBLIC_KEY: &str = include_str!("../../catalog.pub");

/// Sufijo de la dirección de la firma, relativo a la del catálogo.
pub const SIGNATURE_SUFFIX: &str = ".sig";

/// Tope de tamaño de una firma (la de minisign pesa ~350 bytes).
pub const MAX_SIGNATURE_BYTES: usize = 4096;

/// Texto sin las líneas de comentario propias del archivo de clave (`# ...`) ni espacios sobrantes.
fn without_comments(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// El contenido de un archivo minisign puede venir tal cual (texto) o en base64 (como lo deja
/// `tauri signer`): se prueba primero el texto y después el base64 de ese texto.
fn decode_either<T>(text: &str, decode: impl Fn(&str) -> Option<T>) -> Option<T> {
    let text = text.trim();
    decode(text).or_else(|| {
        let raw = STANDARD.decode(text.as_bytes()).ok()?;
        decode(std::str::from_utf8(&raw).ok()?)
    })
}

/// La clave configurada: `Ok(None)` si está vacía (transición); error si tiene algo que no es una clave.
pub fn parse_public_key(text: &str) -> Result<Option<PublicKey>, String> {
    let text = without_comments(text);
    if text.is_empty() {
        return Ok(None);
    }
    // Tres formas: el `.pub` de minisign (dos líneas), ese mismo en base64 (`tauri signer`) y la
    // línea de la clave sola.
    decode_either(&text, |t| PublicKey::decode(t).ok())
        .or_else(|| PublicKey::from_base64(&text).ok())
        .map(Some)
        .ok_or_else(|| "la clave pública del catálogo no tiene un formato válido".to_string())
}

/// Comprueba que `signature` (texto de minisign, tal cual o en base64) firma exactamente `body` con `key`.
pub fn verify(key: &PublicKey, body: &[u8], signature: &str) -> Result<(), String> {
    let sig = decode_either(signature, |t| Signature::decode(t).ok())
        .ok_or_else(|| "la firma no tiene un formato válido".to_string())?;
    key.verify(body, &sig, true).map_err(|e| e.to_string())
}
