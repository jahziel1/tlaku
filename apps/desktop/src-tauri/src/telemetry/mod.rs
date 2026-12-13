//! Telemetría de uso y errores (diseño: `docs/diseno-telemetria.md`; comandos: `docs/app-api/telemetria.md`).
//!
//! # Qué hace este módulo
//!
//! Acumula en memoria eventos de lista cerrada (`schema.rs`), los agrega (`agg.rs`) y, **solo si esta
//! compilación trae `TLAKU_TELEMETRY_CONFIG_URL`**, los manda en lotes a un servidor propio. Sin esa
//! variable (compilaciones propias, desarrollo, CI, forks) el módulo **no hace nada de red ni de
//! disco**: solo acumula en memoria para «Qué datos manda Tlaku» (`telemetry_preview`).
//!
//! - Cuándo sale algo: al arrancar (lo pendiente en `telemetry-queue.jsonl`, incluido el lote que se
//!   guardó al cerrar) y cada 4 horas de uso. Nunca mientras hay un trabajo en la máquina, y siempre
//!   en una tarea aparte de tokio, nunca en el hilo de la máquina.
//! - **Al cerrar no se espera a la red**: el lote en curso se escribe en la cola de disco y sale en el
//!   siguiente arranque ([`shutdown`]).
//! - `sid` nuevo por arranque (solo en memoria); `did` nuevo cada día local (`telemetry-day.json`).
//! - Nada personal: ningún campo admite texto libre (ver `schema.rs`). Los mensajes de error, rutas y
//!   nombres nunca entran.
//!
//! # Cómo anotar un evento desde Rust
//!
//! ```ignore
//! use crate::telemetry::{self, Event};
//! telemetry::record(Event::Feature { id: "shapes.rect".into(), n: 1 });
//! telemetry::record(Event::Error { code: "gcode_zero_power".into(), place: "machine.start".into() });
//! ```
//!
//! [`record`] valida contra el esquema: un evento inválido se ignora en silencio (en depuración se
//! imprime el motivo). Cuesta un candado y un `push`; se puede llamar desde cualquier hilo.
//! `schema.rs` trae ayudas para pasar valores de la app a los permitidos (`normalize_firmware`,
//! `bed_label`, `minutes_bucket`, `layers_bucket`). La interfaz anota con `telemetry_record`.

// Los eventos de uso, máquina, trabajos y errores los anota la interfaz con `telemetry_record` (un solo punto
// por tipo, ver `docs/app-api/telemetria.md`); desde Rust solo el gancho de pánico (`crash.rs`). La API para
// anotar desde Rust (`record`, las ayudas de `schema`) queda lista y probada para el próximo evento que nazca
// en el motor, pero hoy nadie la llama fuera de las pruebas.
#![allow(dead_code)]

mod agg;
mod config;
mod crash;
mod env;
mod ids;
mod schema;
mod send;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_crash;
#[cfg(test)]
mod tests_net;
#[cfg(test)]
mod tests_state;

#[allow(unused_imports)]
pub use schema::{Event, bed_label, layers_bucket, minutes_bucket, normalize_firmware};

use agg::Accumulator;
use schema::{AppInfo, Batch};
use send::Queue;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Lo que devuelve `telemetry_preview`: el próximo lote tal cual saldría y si esta compilación manda.
#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    /// `true` si esta compilación manda datos (trae la dirección de configuración).
    pub enabled: bool,
    pub batch: Batch,
}

struct Inner {
    acc: Accumulator,
    ids: ids::Ids,
    locale: &'static str,
    ui: &'static str,
    /// Carpeta de datos; `Some` solo si la telemetría está encendida (la única que toca el disco).
    dir: Option<PathBuf>,
    /// Datos del equipo ya leídos (`None` dentro = este sistema no está en la lista cerrada).
    base: Option<Option<AppInfo>>,
}

/// Estado de la telemetría. Hay uno global ([`global`]); las pruebas crean los suyos.
pub struct Telemetry {
    inner: Mutex<Inner>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}

fn debug_log(msg: &str) {
    if cfg!(debug_assertions) {
        eprintln!("[telemetria] {msg}");
    }
}

impl Telemetry {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                acc: Accumulator::default(),
                ids: ids::Ids::default(),
                locale: "es",
                ui: "full",
                dir: None,
                base: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Enciende el envío y el disco, con `dir` como carpeta de datos. Devuelve `false` (y queda
    /// apagada) si este sistema no está en la lista cerrada del esquema.
    pub fn enable(&self, dir: PathBuf) -> bool {
        let mut g = self.lock();
        if base_info(&mut g).is_none() {
            return false;
        }
        g.dir = Some(dir);
        true
    }

    pub fn enabled(&self) -> bool {
        self.lock().dir.is_some()
    }

    /// Anota un evento. Uno que no cumple el esquema se ignora en silencio.
    pub fn record(&self, event: Event) {
        if let Err(field) = event.validate() {
            debug_log(&format!("evento ignorado ({field})"));
            return;
        }
        self.lock().acc.push(event);
    }

    /// Anota un evento que mandó la interfaz (JSON). Ignora lo inválido y `session_start`.
    pub fn record_ui(&self, value: &serde_json::Value) {
        match schema::parse_ui_event(value) {
            Ok(event) => self.lock().acc.push(event),
            Err(why) => debug_log(&format!("evento de la interfaz ignorado ({why})")),
        }
    }

    /// Idioma y modo de la interfaz actuales. Valores fuera de la lista se ignoran.
    pub fn set_context(&self, locale: &str, ui: &str) {
        let mut g = self.lock();
        if let Some(l) = schema::LOCALE.iter().find(|v| **v == locale) {
            g.locale = l;
        }
        if let Some(u) = schema::UI.iter().find(|v| **v == ui) {
            g.ui = u;
        }
    }

    /// El próximo lote tal cual saldría, sin sacarlo del acumulador.
    pub fn preview(&self) -> Preview {
        let mut g = self.lock();
        let events = g.acc.peek_batch();
        let enabled = g.dir.is_some();
        let batch = make_batch(&mut g, events, true).expect("la vista previa siempre arma un lote");
        Preview { enabled, batch }
    }

    /// Saca todo lo acumulado como lotes ya serializados (cada uno cabe en el límite del servidor).
    pub fn take_batches(&self) -> Vec<String> {
        take_batches_locked(&mut self.lock())
    }

    /// La cola en disco, si la telemetría está encendida.
    pub fn queue(&self) -> Option<Queue> {
        self.lock().dir.as_deref().map(Queue::new)
    }

    /// Un cierre inesperado (gancho de pánico): anota el evento y escribe **en el acto** todo lo
    /// acumulado en la cola de disco, porque el proceso puede morir justo después. Usa `try_lock`: si el
    /// pánico ocurrió con el candado en la mano (en este mismo hilo), no se espera (sería un bloqueo) y el
    /// cierre se pierde. Con la telemetría apagada solo queda en memoria.
    pub fn record_crash_now(&self, event: Event) {
        if event.validate().is_err() {
            return;
        }
        let Ok(mut g) = self.inner.try_lock() else {
            return;
        };
        g.acc.push(event);
        let Some(dir) = g.dir.clone() else { return };
        let batches = take_batches_locked(&mut g);
        drop(g);
        Queue::new(&dir).push(&batches);
    }

    /// Al cerrar: escribe lo acumulado en la cola de disco. **Sin red**, para no retrasar el cierre.
    /// Con la telemetría apagada no hace nada.
    pub fn save_on_exit(&self) {
        let Some(queue) = self.queue() else { return };
        queue.push(&self.take_batches());
    }
}

fn take_batches_locked(g: &mut Inner) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(events) = g.acc.take_batch() {
        if let Some(batch) = make_batch(g, events, false)
            && let Ok(text) = serde_json::to_string(&batch)
        {
            out.push(text);
        }
    }
    out
}

fn base_info(g: &mut Inner) -> Option<AppInfo> {
    if g.base.is_none() {
        g.base = Some(env::detect(g.locale, g.ui));
    }
    g.base.clone().flatten()
}

/// Arma el lote con los datos vigentes. `placeholder`: si el sistema no está en la lista cerrada
/// (solo la vista previa), rellena con lo que haya en vez de fallar.
fn make_batch(g: &mut Inner, events: Vec<Event>, placeholder: bool) -> Option<Batch> {
    let mut app = match base_info(g) {
        Some(app) => app,
        None if placeholder => AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            os_major: "0".to_string(),
            arch: std::env::consts::ARCH.to_string(),
            locale: String::new(),
            install: "other".to_string(),
            ui: String::new(),
        },
        None => return None,
    };
    app.locale = g.locale.to_string();
    app.ui = g.ui.to_string();
    let dir = g.dir.clone();
    let did = g.ids.did(&ids::local_day(), dir.as_deref());
    Some(Batch {
        v: 1,
        sid: g.ids.sid().to_string(),
        did,
        app,
        events,
    })
}

// ---------------------------------------------------------------------------------------------
// Estado global y función pública para el resto de la app
// ---------------------------------------------------------------------------------------------

static GLOBAL: OnceLock<Telemetry> = OnceLock::new();

/// La telemetría de esta ejecución.
pub fn global() -> &'static Telemetry {
    GLOBAL.get_or_init(Telemetry::new)
}

/// Anota un evento (ver el encabezado del módulo). Barato y seguro desde cualquier hilo.
pub fn record(event: Event) {
    global().record(event);
}

// ---------------------------------------------------------------------------------------------
// Envío en segundo plano
// ---------------------------------------------------------------------------------------------

/// «¿Hay un trabajo en curso en la máquina?»
pub type Busy = Arc<dyn Fn() -> bool + Send + Sync>;

/// Tiempos del envío (en las pruebas se acortan).
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Primer envío de lo acumulado en esta sesión, contado desde el arranque. Así cuenta también
    /// quien abre la app una sola vez (sin él, su sesión solo saldría en un arranque siguiente).
    pub first: Duration,
    /// Cada cuánto se manda lo acumulado después del primer envío.
    pub interval: Duration,
    /// Cada cuánto se vuelve a mirar si terminó el trabajo en curso.
    pub idle_poll: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(15 * 60),
            interval: Duration::from_secs(4 * 3600),
            idle_poll: Duration::from_secs(30),
        }
    }
}

async fn wait_idle(busy: &Busy, timing: &Timing) {
    while busy() {
        tokio::time::sleep(timing.idle_poll).await;
    }
}

/// Arranque del envío: pide la configuración (una vez, 5 s), espera a que no haya trabajo y vacía la
/// cola. `None` si no hay servidor este arranque (nada sale; los lotes siguen en la cola).
pub async fn startup(
    t: &Telemetry,
    config_url: &str,
    busy: &Busy,
    timing: &Timing,
) -> Option<(reqwest::Client, String)> {
    let client = config::client()?;
    let endpoint = config::fetch_endpoint(&client, config_url).await?;
    wait_idle(busy, timing).await;
    if let Some(queue) = t.queue() {
        send::flush_queue(&client, &endpoint, &queue).await;
    }
    Some((client, endpoint))
}

/// Un turno de envío: primero lo viejo de la cola; si salió todo, lo acumulado ahora. Lo que falle
/// queda en la cola.
pub async fn tick(
    t: &Telemetry,
    client: &reqwest::Client,
    endpoint: &str,
    busy: &Busy,
    timing: &Timing,
) {
    wait_idle(busy, timing).await;
    let Some(queue) = t.queue() else { return };
    let batches = t.take_batches();
    if send::flush_queue(client, endpoint, &queue).await {
        send::deliver(client, endpoint, Some(&queue), batches).await;
    } else {
        queue.push(&batches);
    }
}

/// Tarea de segundo plano: arranque, un turno a `timing.first` de abrir y luego uno cada
/// `timing.interval`.
pub async fn run(t: &'static Telemetry, config_url: String, busy: Busy, timing: Timing) {
    let started = tokio::time::Instant::now();
    let Some((client, endpoint)) = startup(t, &config_url, &busy, &timing).await else {
        debug_log("sin servidor este arranque: no se manda nada");
        return;
    };
    tokio::time::sleep_until(started + timing.first).await;
    tick(t, &client, &endpoint, &busy, &timing).await;
    loop {
        tokio::time::sleep(timing.interval).await;
        tick(t, &client, &endpoint, &busy, &timing).await;
    }
}

/// ¿Hay un trabajo transmitiéndose en la máquina conectada? GRBL lo sabe directamente; Ruida, K40 y
/// galvo lo dicen por su estado (`Run`, `Hold` o `Home`).
fn machine_busy(app: &AppHandle) -> bool {
    use crate::machine::active::Machine;
    use tlaku_doc::MachineState;
    let Ok(machine) = app.state::<crate::commands::AppState>().machine() else {
        return false;
    };
    match &machine {
        Machine::Grbl(h) => h.is_streaming(),
        other => other.status_report().is_some_and(|r| {
            matches!(
                r.state,
                MachineState::Run | MachineState::Hold | MachineState::Home
            )
        }),
    }
}

/// Arranque de la app (`setup` de Tauri): anota `session_start` y, si esta compilación trae la
/// dirección de configuración, enciende el envío en segundo plano. Sin ella no hace nada más.
pub fn start(app: &AppHandle) {
    crash::install_panic_hook();
    let t = global();
    let url = config::config_url();
    let dir = url.as_ref().and_then(|_| app.path().app_data_dir().ok());
    if let Some(url) = begin(t, url, dir) {
        let handle = app.clone();
        let busy: Busy = Arc::new(move || machine_busy(&handle));
        tauri::async_runtime::spawn(run(t, url, busy, Timing::default()));
    }
}

/// Parte síncrona del arranque: anota `session_start` y, solo si hay dirección de configuración **y**
/// carpeta de datos, enciende el envío y devuelve la dirección para la tarea de fondo. Sin una de las
/// dos no toca el disco ni la red.
fn begin(t: &Telemetry, config_url: Option<String>, dir: Option<PathBuf>) -> Option<String> {
    t.record(Event::SessionStart);
    let (url, dir) = (config_url?, dir?);
    t.enable(dir).then_some(url)
}

/// Cierre de la app: guarda lo acumulado en la cola de disco, sin red. Si no pasa nada, nada se pierde
/// más que unos conteos.
pub fn shutdown() {
    global().save_on_exit();
}

// ---------------------------------------------------------------------------------------------
// Comandos de Tauri (la interfaz). Nunca devuelven error: una falla aquí no se muestra al usuario.
// ---------------------------------------------------------------------------------------------

/// La interfaz anota un evento. Se valida contra la lista cerrada; uno inválido se ignora.
#[tauri::command]
pub fn telemetry_record(event: serde_json::Value) {
    global().record_ui(&event);
}

/// Idioma (`es`/`en`) y modo (`simple`/`full`) actuales de la interfaz.
#[tauri::command]
pub fn telemetry_set_context(locale: String, ui: String) {
    global().set_context(&locale, &ui);
}

/// El próximo lote tal cual saldría y si esta compilación manda datos.
#[tauri::command]
pub async fn telemetry_preview() -> Preview {
    global().preview()
}
