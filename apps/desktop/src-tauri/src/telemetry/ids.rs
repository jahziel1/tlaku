//! Identificadores: `sid` (uno por arranque, solo en memoria) y `did` (uno por día local).
//!
//! No hay identificador fijo por instalación: el `did` se tira al cambiar la fecha local y solo se
//! guarda en `telemetry-day.json` (`{day, did}`) para reutilizarlo ese mismo día entre arranques.
//! Sin carpeta de datos (compilación sin telemetría) todo queda en memoria y nada toca el disco.

use super::schema::is_hex32;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Archivo con el estado del día, dentro de `app_data_dir`.
pub const DAY_FILE: &str = "telemetry-day.json";

/// 16 bytes al azar del sistema, en hexadecimal (32 caracteres).
pub fn random_hex() -> String {
    let mut buf = [0u8; 16];
    // Sin azar del sistema no hay identificador que valga; uno fijo sería peor que ninguno, pero
    // `getrandom` no falla en las plataformas que Tlaku soporta. Se cae a un valor del reloj.
    if getrandom::fill(&mut buf).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        buf.copy_from_slice(&nanos.to_le_bytes());
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Fecha local de hoy (`AAAA-MM-DD`).
pub fn local_day() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[derive(Serialize, Deserialize)]
struct DayFile {
    day: String,
    did: String,
}

/// `sid` del arranque y `did` del día.
#[derive(Debug)]
pub struct Ids {
    sid: String,
    /// `(día, did)` vigentes.
    day: Option<(String, String)>,
}

impl Default for Ids {
    fn default() -> Self {
        Self {
            sid: random_hex(),
            day: None,
        }
    }
}

impl Ids {
    pub fn sid(&self) -> &str {
        &self.sid
    }

    /// El `did` de `today`. Si cambió el día, uno nuevo. Con `dir` lo lee o lo guarda en
    /// `telemetry-day.json`; sin `dir` queda solo en memoria.
    pub fn did(&mut self, today: &str, dir: Option<&Path>) -> String {
        if let Some((day, did)) = &self.day
            && day == today
        {
            return did.clone();
        }
        let from_disk = dir.and_then(|d| read_day(d, today));
        let did = from_disk.unwrap_or_else(|| {
            let fresh = random_hex();
            if let Some(d) = dir {
                write_day(d, today, &fresh);
            }
            fresh
        });
        self.day = Some((today.to_string(), did.clone()));
        did
    }
}

fn read_day(dir: &Path, today: &str) -> Option<String> {
    let text = fs::read_to_string(dir.join(DAY_FILE)).ok()?;
    let file: DayFile = serde_json::from_str(&text).ok()?;
    (file.day == today && is_hex32(&file.did)).then_some(file.did)
}

fn write_day(dir: &Path, today: &str, did: &str) {
    let file = DayFile {
        day: today.to_string(),
        did: did.to_string(),
    };
    if let Ok(text) = serde_json::to_string(&file) {
        let _ = fs::create_dir_all(dir);
        let _ = crate::engine::write_atomic(&dir.join(DAY_FILE), &text);
    }
}
