//! Documentos abiertos por el servidor.
//!
//! Cada documento tiene un `doc_id` aleatorio que crea el servidor y una `revision` que sube en
//! cada cambio (lote de `apply_ops`, `set_layer`, deshacer). Antes de cada cambio se guarda una
//! copia para `tlaku_undo`: deshace el último lote del agente en ese documento.
//!
//! El estado vive en memoria: lo que no se guarda con `tlaku_save_as` se pierde al cerrar el
//! servidor. (En el modo en vivo de la fase M2 el documento es el de la app; aquí es una copia.)

use crate::error::{ToolError, ToolResult};
use crate::fail;
use std::path::PathBuf;
use tlaku_doc::Document;

/// Documentos abiertos a la vez.
const MAX_OPEN_DOCS: usize = 32;
/// Lotes que se pueden deshacer por documento.
const MAX_UNDO: usize = 50;
/// Cambios recientes que se recuerdan para explicar un conflicto de revisión.
const MAX_LOG: usize = 50;

/// Tamaño de cama por omisión de un documento (mm).
pub const DEFAULT_BED_MM: [f64; 2] = [400.0, 400.0];

#[derive(Debug, Clone)]
struct UndoEntry {
    doc: Document,
    label: String,
}

#[derive(Debug, Clone)]
pub struct ChangeNote {
    /// Revisión que produjo el cambio.
    pub revision: u64,
    pub label: String,
}

#[derive(Debug)]
pub struct OpenDoc {
    pub id: String,
    pub doc: Document,
    pub revision: u64,
    /// Archivo `.tlaku` de donde vino o donde se guardó por última vez.
    pub path: Option<PathBuf>,
    /// Cama (ancho, alto) en mm: sirve para dibujar la vista y avisar de lo que se sale.
    pub bed_mm: [f64; 2],
    /// Revisión guardada en disco por última vez (`None` si nunca).
    pub saved_revision: Option<u64>,
    undo: Vec<UndoEntry>,
    log: Vec<ChangeNote>,
}

impl OpenDoc {
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn dirty(&self) -> bool {
        self.saved_revision != Some(self.revision)
    }

    /// Aplica un cambio ya calculado: guarda la copia para deshacer, sube la revisión y devuelve
    /// la nueva.
    pub fn commit(&mut self, new_doc: Document, label: &str) -> u64 {
        let old = std::mem::replace(&mut self.doc, new_doc);
        self.undo.push(UndoEntry {
            doc: old,
            label: label.to_string(),
        });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.bump(label)
    }

    fn bump(&mut self, label: &str) -> u64 {
        self.revision += 1;
        self.log.push(ChangeNote {
            revision: self.revision,
            label: label.to_string(),
        });
        if self.log.len() > MAX_LOG {
            self.log.remove(0);
        }
        self.revision
    }

    /// Deshace el último lote. Devuelve su etiqueta y la revisión nueva (la revisión nunca baja:
    /// deshacer también es un cambio).
    pub fn undo(&mut self) -> Option<(String, u64)> {
        let entry = self.undo.pop()?;
        self.doc = entry.doc;
        let rev = self.bump(&format!("undo: {}", entry.label));
        Some((entry.label, rev))
    }

    /// Error de conflicto si `base` no es la revisión actual, con lo que cambió desde entonces.
    pub fn check_base(&self, base: Option<u64>) -> ToolResult<()> {
        let Some(base) = base else { return Ok(()) };
        if base == self.revision {
            return Ok(());
        }
        let since: Vec<String> = self
            .log
            .iter()
            .filter(|n| n.revision > base)
            .map(|n| format!("rev {}: {}", n.revision, n.label))
            .collect();
        let what = if since.is_empty() {
            String::new()
        } else {
            format!(" Changes since then: {}.", since.join("; "))
        };
        fail!(
            "Revision conflict: base_revision is {base} but document '{}' is at revision {}.{what} \
             Nothing was applied. Re-read the document (tlaku_doc_info / tlaku_list_objects) and resend the batch with base_revision {}.",
            self.id,
            self.revision,
            self.revision
        )
    }
}

#[derive(Debug, Default)]
pub struct Workspace {
    docs: Vec<OpenDoc>,
}

fn random_id() -> String {
    let mut bytes = [0u8; 5];
    if getrandom::fill(&mut bytes).is_err() {
        // Sin fuente de azar del sistema: se cae al reloj (el id no es un secreto, solo un nombre).
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes.copy_from_slice(&nanos.to_le_bytes()[..5]);
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("doc_{hex}")
}

impl Workspace {
    pub fn insert(
        &mut self,
        doc: Document,
        path: Option<PathBuf>,
        bed_mm: [f64; 2],
    ) -> ToolResult<&mut OpenDoc> {
        if self.docs.len() >= MAX_OPEN_DOCS {
            fail!(
                "Too many open documents ({MAX_OPEN_DOCS}). Reuse one of the open documents (see the doc_id values returned earlier)."
            );
        }
        let mut id = random_id();
        while self.docs.iter().any(|d| d.id == id) {
            id = random_id();
        }
        let saved_revision = path.as_ref().map(|_| 0);
        self.docs.push(OpenDoc {
            id,
            doc,
            revision: 0,
            path,
            bed_mm,
            saved_revision,
            undo: Vec::new(),
            log: Vec::new(),
        });
        Ok(self.docs.last_mut().expect("recién agregado"))
    }

    pub fn get_mut(&mut self, id: &str) -> ToolResult<&mut OpenDoc> {
        if !self.docs.iter().any(|d| d.id == id) {
            return Err(self.unknown(id));
        }
        Ok(self
            .docs
            .iter_mut()
            .find(|d| d.id == id)
            .expect("comprobado arriba"))
    }

    fn unknown(&self, id: &str) -> ToolError {
        let open: Vec<&str> = self.docs.iter().map(|d| d.id.as_str()).collect();
        ToolError::new(if open.is_empty() {
            format!(
                "Unknown doc_id '{id}': no document is open. Call tlaku_open_document first (open a file or create an empty one)."
            )
        } else {
            format!(
                "Unknown doc_id '{id}'. Open documents: {}. Use one of them or call tlaku_open_document.",
                open.join(", ")
            )
        })
    }
}
