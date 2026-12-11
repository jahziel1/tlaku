//! Acumulador en memoria de los eventos que todavía no salen.
//!
//! - `feature` se **agrega** por id (suma `n`): un id es un evento por lote, no uno por clic.
//! - `error` y `crash` no llevan conteo en el esquema (el servidor cuenta uno por evento), así que
//!   cada vez que ocurren es un evento: hasta [`MAX_EVENTS`] por lote. Lo que no cabe se corta en
//!   otro lote.
//! - La memoria tiene tope: si algo entra en bucle (un error repetido miles de veces), lo de más se
//!   descarta; la telemetría nunca debe costar memoria ni tiempo.

use super::schema::{Event, MAX_BATCH_BYTES, MAX_EVENTS};
use std::collections::BTreeMap;

/// Eventos sueltos que se guardan como mucho en memoria (sin contar las funciones agregadas).
const MAX_PENDING: usize = 2_000;
/// Ids de función distintos que se guardan como mucho.
const MAX_FEATURES: usize = 600;
/// Margen para lo que no son eventos (`v`, ids, `app`) al medir el tamaño de un lote.
const BATCH_OVERHEAD: usize = 400;

#[derive(Debug, Default, Clone)]
pub struct Accumulator {
    /// Eventos que no se agregan (`session_start`, `machine`, `job`, `error`, `crash`), en orden.
    loose: Vec<Event>,
    features: BTreeMap<String, u32>,
}

impl Accumulator {
    /// Anota un evento (ya validado). `feature` se suma; lo demás se encola.
    pub fn push(&mut self, event: Event) {
        match event {
            Event::Feature { id, n } => {
                if let Some(total) = self.features.get_mut(&id) {
                    *total = total.saturating_add(n).min(1_000_000);
                } else if self.features.len() < MAX_FEATURES {
                    self.features.insert(id, n.min(1_000_000));
                }
            }
            other => {
                if self.loose.len() < MAX_PENDING {
                    self.loose.push(other);
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.loose.is_empty() && self.features.is_empty()
    }

    /// Saca el siguiente lote de eventos: como mucho [`MAX_EVENTS`] y [`MAX_BATCH_BYTES`] en total
    /// (con el margen de la cabecera). `None` si no hay nada. Lo que no cabe se queda para el siguiente.
    pub fn take_batch(&mut self) -> Option<Vec<Event>> {
        let mut out: Vec<Event> = Vec::new();
        let mut bytes = BATCH_OVERHEAD;
        let fits = |event: &Event, out_len: usize, bytes: &mut usize| -> bool {
            let size = serde_json::to_string(event).map_or(0, |s| s.len() + 1);
            if out_len >= MAX_EVENTS || (out_len > 0 && *bytes + size > MAX_BATCH_BYTES) {
                return false;
            }
            *bytes += size;
            true
        };
        let mut taken = 0;
        for event in &self.loose {
            if !fits(event, out.len(), &mut bytes) {
                break;
            }
            out.push(event.clone());
            taken += 1;
        }
        self.loose.drain(..taken);
        // Las funciones entran después de lo suelto, si queda lugar; si no, esperan al lote siguiente.
        let ids: Vec<String> = self.features.keys().cloned().collect();
        for id in ids {
            let n = self.features[&id];
            let event = Event::Feature { id: id.clone(), n };
            if !fits(&event, out.len(), &mut bytes) {
                break;
            }
            self.features.remove(&id);
            out.push(event);
        }
        if out.is_empty() { None } else { Some(out) }
    }

    /// El próximo lote sin sacarlo (para la vista previa).
    pub fn peek_batch(&self) -> Vec<Event> {
        self.clone().take_batch().unwrap_or_default()
    }
}
