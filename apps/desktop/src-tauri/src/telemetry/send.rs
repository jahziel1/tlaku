//! Envío de lotes y cola en disco.
//!
//! Política por respuesta: `2xx` (el servidor da 204) = listo; `4xx` = el lote se descarta (reintentar
//! no lo arreglaría); `5xx`, una redirección o un fallo de red = **a la cola** y se reintenta al
//! siguiente arranque, sin bucles. La cola es `telemetry-queue.jsonl` (un lote por línea) con tope de
//! [`MAX_QUEUE_BATCHES`] lotes o [`MAX_QUEUE_BYTES`] bytes: al pasarse se tiran los más viejos.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Archivo de la cola, dentro de `app_data_dir`.
pub const QUEUE_FILE: &str = "telemetry-queue.jsonl";
pub const MAX_QUEUE_BATCHES: usize = 20;
pub const MAX_QUEUE_BYTES: usize = 512 * 1024;

/// Una sola mano a la vez sobre el archivo de la cola (el cierre y el envío en segundo plano).
static QUEUE_LOCK: Mutex<()> = Mutex::new(());

/// Qué pasó con un lote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Entregado (2xx).
    Sent,
    /// Rechazado por el servidor (4xx): no se reintenta.
    Dropped,
    /// Falló (5xx, red, redirección): se guarda para el siguiente arranque.
    Retry,
}

/// Cola en disco de una carpeta.
#[derive(Debug, Clone)]
pub struct Queue {
    path: PathBuf,
}

impl Queue {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(QUEUE_FILE),
        }
    }

    fn read_locked(&self) -> Vec<String> {
        fs::read_to_string(&self.path)
            .map(|t| {
                t.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn write_locked(&self, mut lines: Vec<String>) {
        // Los topes: se tiran los más viejos (los del principio).
        if lines.len() > MAX_QUEUE_BATCHES {
            lines.drain(..lines.len() - MAX_QUEUE_BATCHES);
        }
        let mut total: usize = lines.iter().map(|l| l.len() + 1).sum();
        while total > MAX_QUEUE_BYTES && !lines.is_empty() {
            total -= lines.remove(0).len() + 1;
        }
        if lines.is_empty() {
            let _ = fs::remove_file(&self.path);
            return;
        }
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut text = lines.join("\n");
        text.push('\n');
        let _ = crate::engine::write_atomic(&self.path, &text);
    }

    /// Lotes guardados, del más viejo al más nuevo.
    pub fn load(&self) -> Vec<String> {
        let _g = QUEUE_LOCK.lock();
        self.read_locked()
    }

    /// Agrega lotes al final (aplicando los topes). Un lote con saltos de línea no cabe en una línea:
    /// los lotes de `serde_json::to_string` nunca los llevan.
    pub fn push(&self, batches: &[String]) {
        if batches.is_empty() {
            return;
        }
        let _g = QUEUE_LOCK.lock();
        let mut lines = self.read_locked();
        lines.extend(batches.iter().filter(|b| !b.contains('\n')).cloned());
        self.write_locked(lines);
    }

    /// Quita de la cola estos lotes (la primera aparición de cada uno).
    pub fn remove(&self, done: &[String]) {
        if done.is_empty() {
            return;
        }
        let _g = QUEUE_LOCK.lock();
        let mut lines = self.read_locked();
        for batch in done {
            if let Some(i) = lines.iter().position(|l| l == batch) {
                lines.remove(i);
            }
        }
        self.write_locked(lines);
    }
}

/// Un `POST` del lote. Nunca falla: todo se resume en un [`Outcome`].
pub async fn post(client: &reqwest::Client, endpoint: &str, body: &str) -> Outcome {
    let response = client
        .post(endpoint)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .send()
        .await;
    match response {
        Ok(r) if r.status().is_success() => Outcome::Sent,
        Ok(r) if r.status().is_client_error() => Outcome::Dropped,
        _ => Outcome::Retry,
    }
}

/// Manda lo que hay en la cola, del más viejo al más nuevo. Se detiene en el primer fallo (los demás
/// siguen en la cola). Lo entregado o descartado sale de la cola. `true` si no quedó nada pendiente.
pub async fn flush_queue(client: &reqwest::Client, endpoint: &str, queue: &Queue) -> bool {
    let mut done = Vec::new();
    let mut complete = true;
    for batch in queue.load() {
        match post(client, endpoint, &batch).await {
            Outcome::Sent | Outcome::Dropped => done.push(batch),
            Outcome::Retry => {
                complete = false;
                break;
            }
        }
    }
    queue.remove(&done);
    complete
}

/// Manda lotes nuevos. Los que fallan con `Retry` van a la cola (si hay carpeta); no se reintenta
/// aquí. Tras el primer fallo el resto se guarda sin intentar (la red no está).
pub async fn deliver(
    client: &reqwest::Client,
    endpoint: &str,
    queue: Option<&Queue>,
    batches: Vec<String>,
) {
    let mut failed = Vec::new();
    for batch in batches {
        if !failed.is_empty() {
            failed.push(batch);
            continue;
        }
        if post(client, endpoint, &batch).await == Outcome::Retry {
            failed.push(batch);
        }
    }
    if let Some(queue) = queue {
        queue.push(&failed);
    }
}
