//! Tipos del lote y de los eventos de la telemetría, con el JSON exacto del esquema v1
//! (`telemetry/schema/v1.json`, compartido con el Worker) y su validación.
//!
//! El esquema es una **lista cerrada**: ningún campo de texto admite texto libre. Aquí cada patrón
//! está escrito a mano (sin la crate `regex` en producción) y una prueba (`tests.rs`) lo compara con
//! los patrones del JSON del esquema, así que ambos lados no se pueden separar sin que falle.
//! Los campos de texto nunca llevan `/`, `\` ni `:` (la única excepción es `crash.at`, que lleva `:`
//! antes del número de línea).

use serde::{Deserialize, Serialize};

/// Un evento. `t` es la etiqueta del JSON; los campos sobrantes se rechazan al leerlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// Un arranque de la app. Lo anota Rust al iniciar; la interfaz no puede mandarlo.
    SessionStart,
    /// Uso de una función: `id` de un comando del registro y cuántas veces en la sesión.
    Feature { id: String, n: u32 },
    /// Resultado de conectar con una máquina.
    Machine {
        kind: String,
        fw: String,
        bed: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        err: Option<String>,
    },
    /// Fin de un trabajo (solo intervalos, nunca valores exactos).
    Job {
        kind: String,
        mode: String,
        result: String,
        min: String,
        layers: String,
    },
    /// Un error con código estable; nunca su mensaje.
    Error {
        code: String,
        #[serde(rename = "where")]
        place: String,
    },
    /// Un cierre inesperado: módulo y línea de nuestro código, nunca la ruta ni el mensaje.
    Crash { src: String, at: String },
}

/// Datos de la app que van en cada lote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub os_major: String,
    pub arch: String,
    pub locale: String,
    pub install: String,
    pub ui: String,
}

/// Un lote tal como sale hacia el servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    pub v: u32,
    pub sid: String,
    pub did: String,
    pub app: AppInfo,
    pub events: Vec<Event>,
}

/// Máximo de eventos por lote (el servidor rechaza más).
pub const MAX_EVENTS: usize = 200;
/// Tamaño máximo de un lote en bytes (el servidor rechaza más; aquí queda margen).
pub const MAX_BATCH_BYTES: usize = 60 * 1024;

pub const OS: &[&str] = &["macos", "windows", "linux"];
pub const ARCH: &[&str] = &["x86_64", "aarch64"];
pub const LOCALE: &[&str] = &["es", "en"];
pub const INSTALL: &[&str] = &[
    "dmg", "msi", "nsis", "appimage", "deb", "rpm", "flatpak", "brew", "winget", "other",
];
pub const UI: &[&str] = &["simple", "full"];
pub const DEVICE_KIND: &[&str] = &[
    "grbl",
    "grbl_m3",
    "grbl_hal",
    "fluid_nc",
    "grbl_lpc",
    "smoothie",
    "marlin",
    "custom_gcode",
    "ruida",
    "lhy_micro",
    "galvo",
];
pub const JOB_MODE: &[&str] = &["cut", "raster", "mixed", "galvo"];
pub const JOB_RESULT: &[&str] = &["finished", "cancelled", "error", "alarm", "interrupted"];
pub const JOB_MINUTES: &[&str] = &["<1", "1-5", "5-15", "15-60", ">60"];
pub const JOB_LAYERS: &[&str] = &["1", "2-3", "4-8", ">8"];
pub const CRASH_SRC: &[&str] = &["rust", "ui"];

fn all(s: &str, ok: impl Fn(char) -> bool) -> bool {
    s.chars().all(ok)
}

fn lower_id(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
}

/// `^[0-9a-f]{32}$`
pub fn is_hex32(s: &str) -> bool {
    s.len() == 32 && all(s, |c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// `^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(-[a-z0-9.]{1,16})?$`
pub fn is_version(s: &str) -> bool {
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| (1..=4).contains(&p.len()) && all(p, |c| c.is_ascii_digit()))
        && pre.is_none_or(|p| {
            (1..=16).contains(&p.len())
                && all(p, |c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.'
                })
        })
}

/// `^[0-9]{1,3}$`
pub fn is_os_major(s: &str) -> bool {
    (1..=3).contains(&s.len()) && all(s, |c| c.is_ascii_digit())
}

/// `^[a-z0-9_]{1,40}(\.[a-z0-9_]{1,40}){0,3}$` (`feature.id` y `error.where`).
pub fn is_dotted_id(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    (1..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|p| (1..=40).contains(&p.len()) && all(p, lower_id))
}

/// `^[a-z0-9_]{1,48}$` (`error.code`, `machine.err`).
pub fn is_code(s: &str) -> bool {
    (1..=48).contains(&s.len()) && all(s, lower_id)
}

/// `^[a-z0-9 ._-]{0,32}$`
pub fn is_firmware(s: &str) -> bool {
    s.len() <= 32
        && all(s, |c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, ' ' | '.' | '_' | '-')
        })
}

/// `^([0-9]{1,5}x[0-9]{1,5})?$`
pub fn is_bed(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    match s.split_once('x') {
        Some((a, b)) => [a, b]
            .iter()
            .all(|p| (1..=5).contains(&p.len()) && all(p, |c| c.is_ascii_digit())),
        None => false,
    }
}

/// `^[A-Za-z0-9_.-]{1,64}(::[A-Za-z0-9_.-]{1,64}){0,6}:[0-9]{1,6}$`
pub fn is_crash_at(s: &str) -> bool {
    let Some((module, line)) = s.rsplit_once(':') else {
        return false;
    };
    if !(1..=6).contains(&line.len()) || !all(line, |c| c.is_ascii_digit()) {
        return false;
    }
    let segs: Vec<&str> = module.split("::").collect();
    (1..=7).contains(&segs.len())
        && segs.iter().all(|p| {
            (1..=64).contains(&p.len())
                && all(p, |c| {
                    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')
                })
        })
}

fn one_of(s: &str, list: &[&str]) -> bool {
    list.contains(&s)
}

impl Event {
    /// ¿Cumple el esquema v1? `Err` lleva el nombre del campo que falla (solo para depuración).
    pub fn validate(&self) -> Result<(), &'static str> {
        fn check(ok: bool, field: &'static str) -> Result<(), &'static str> {
            if ok { Ok(()) } else { Err(field) }
        }
        match self {
            Event::SessionStart => Ok(()),
            Event::Feature { id, n } => {
                check(is_dotted_id(id), "feature.id")?;
                check((1..=1_000_000).contains(n), "feature.n")
            }
            Event::Machine {
                kind, fw, bed, err, ..
            } => {
                check(one_of(kind, DEVICE_KIND), "machine.kind")?;
                check(is_firmware(fw), "machine.fw")?;
                check(is_bed(bed), "machine.bed")?;
                check(err.as_deref().is_none_or(is_code), "machine.err")
            }
            Event::Job {
                kind,
                mode,
                result,
                min,
                layers,
            } => {
                check(one_of(kind, DEVICE_KIND), "job.kind")?;
                check(one_of(mode, JOB_MODE), "job.mode")?;
                check(one_of(result, JOB_RESULT), "job.result")?;
                check(one_of(min, JOB_MINUTES), "job.min")?;
                check(one_of(layers, JOB_LAYERS), "job.layers")
            }
            Event::Error { code, place } => {
                check(is_code(code), "error.code")?;
                check(is_dotted_id(place), "error.where")
            }
            Event::Crash { src, at } => {
                check(one_of(src, CRASH_SRC), "crash.src")?;
                check(is_crash_at(at), "crash.at")
            }
        }
    }

    /// Lo que la interfaz puede anotar: lo mismo, salvo `session_start` (lo anota Rust).
    pub fn validate_from_ui(&self) -> Result<(), &'static str> {
        if matches!(self, Event::SessionStart) {
            return Err("session_start");
        }
        self.validate()
    }
}

/// Lee un evento que manda la interfaz (JSON) y lo valida. Cualquier forma inesperada es `Err`.
pub fn parse_ui_event(value: &serde_json::Value) -> Result<Event, &'static str> {
    let event: Event = serde_json::from_value(value.clone()).map_err(|_| "forma")?;
    event.validate_from_ui()?;
    Ok(event)
}

impl AppInfo {
    /// ¿Cumple el esquema v1?
    pub fn validate(&self) -> Result<(), &'static str> {
        let ok = is_version(&self.version)
            && one_of(&self.os, OS)
            && is_os_major(&self.os_major)
            && one_of(&self.arch, ARCH)
            && one_of(&self.locale, LOCALE)
            && one_of(&self.install, INSTALL)
            && one_of(&self.ui, UI);
        if ok { Ok(()) } else { Err("app") }
    }
}

// ---------------------------------------------------------------------------------------------
// Ayudas para los llamadores (T-3): pasar lo que la app sabe a los valores permitidos.
// ---------------------------------------------------------------------------------------------

/// Firmware normalizado: minúsculas, solo `[a-z0-9 ._-]` y como mucho 32 caracteres. Lo que no cabe
/// se descarta (nunca se manda texto del usuario: solo lo que la controladora dice de sí misma).
pub fn normalize_firmware(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_whitespace() { ' ' } else { c })
        .filter(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, ' ' | '.' | '_' | '-')
        })
        .take(32)
        .collect()
}

/// Área de la cama redondeada a 50 mm (`400x400`); vacía si no hay medidas válidas.
pub fn bed_label(width_mm: f64, height_mm: f64) -> String {
    let round = |v: f64| (v / 50.0).round() * 50.0;
    let (w, h) = (round(width_mm), round(height_mm));
    if w.is_finite() && h.is_finite() && w >= 50.0 && h >= 50.0 && w < 100_000.0 && h < 100_000.0 {
        format!("{}x{}", w as u32, h as u32)
    } else {
        String::new()
    }
}

/// Duración del trabajo en el intervalo permitido.
pub fn minutes_bucket(minutes: f64) -> &'static str {
    match minutes {
        m if m < 1.0 => "<1",
        m if m < 5.0 => "1-5",
        m if m < 15.0 => "5-15",
        m if m <= 60.0 => "15-60",
        _ => ">60",
    }
}

/// Número de capas en el intervalo permitido.
pub fn layers_bucket(layers: usize) -> &'static str {
    match layers {
        0 | 1 => "1",
        2..=3 => "2-3",
        4..=8 => "4-8",
        _ => ">8",
    }
}
