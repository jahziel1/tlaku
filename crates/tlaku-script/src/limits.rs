//! Los topes de un script (sección 4 de `docs/diseno-scripts.md`).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Limits {
    /// Tiempo de reloj de `run`.
    pub run_time: Duration,
    /// Tiempo de reloj al inspeccionar (evaluar el archivo sin llamar a `run`).
    pub inspect_time: Duration,
    /// Memoria del motor.
    pub memory_bytes: usize,
    /// Pila del motor.
    pub stack_bytes: usize,
    /// Operaciones por script.
    pub max_ops: usize,
    /// Tamaño del código del script.
    pub max_source_bytes: usize,
    /// Operaciones serializadas (JSON) en total.
    pub max_ops_bytes: usize,
    /// Tiempo de aplicar el lote sobre la copia del documento (se mira entre operaciones).
    pub batch_time: Duration,
    /// Bandera de cancelar (la interfaz la puede subir a mitad de una corrida).
    pub cancel: Arc<AtomicBool>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            run_time: Duration::from_secs(2),
            inspect_time: Duration::from_millis(500),
            memory_bytes: 32 * 1024 * 1024,
            stack_bytes: 256 * 1024,
            max_ops: 1000,
            max_source_bytes: 64 * 1024,
            max_ops_bytes: 4 * 1024 * 1024,
            batch_time: Duration::from_secs(10),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}
