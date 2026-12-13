//! Documentos abiertos por el servidor.
//!
//! Cada documento tiene un `doc_id` aleatorio que crea el servidor y una `revision` que sube en
//! cada cambio (lote de `apply_ops`, `set_layer`, deshacer). Antes de cada cambio se guarda una
//! copia para `tlaku_undo`: deshace el último lote del agente en ese documento.
//!
//! El estado vive en memoria: lo que no se guarda con `tlaku_save_as` se pierde al cerrar el
//! servidor. En el modo en vivo un documento puede estar **vinculado** a una pestaña de la app
//! (`linked`): sigue siendo una copia local, y cada lote que se confirma aquí se manda a la app
//! (`tools/mod.rs`, `edit_doc`); si la app dice que el usuario cambió el diseño, el lote se
//! descarta y la copia se vuelve a leer de la app.

use crate::error::{ToolError, ToolResult};
use crate::fail;
use serde_json::Value;
use std::path::{Path, PathBuf};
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

/// Pestaña de la app a la que sigue un documento.
#[derive(Debug, Clone)]
pub struct Linked {
    /// Identificador de la pestaña, tal como lo manda la app.
    pub tab_id: Value,
    pub tab_name: String,
    /// Revisión de la pestaña tras el último intercambio con la app.
    pub app_revision: u64,
    /// Modo propuesta: los cambios se quedan en la copia local y solo llegan a la app cuando el
    /// agente los propone (`tlaku_propose_in_app`) y el usuario los aplica.
    pub propose: bool,
    /// Revisión local del documento cuando se sincronizó con la app por última vez (al abrirlo,
    /// al releerlo o al aplicarse una propuesta): si no cambió, no hay nada que proponer.
    pub synced_revision: u64,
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
    /// Pestaña de la app con la que se sincroniza (`None`: documento solo en memoria).
    pub linked: Option<Linked>,
    /// Cómo se calcó cada capa (umbral, banda, plantilla, marco): lo usa
    /// `tlaku_compare_with_reference` para comparar con la misma regla. Solo en memoria.
    pub trace_memos: Vec<crate::compare::TraceMemo>,
    /// Hojas que dejó el último `tlaku_arrange` con varias hojas (para que `check_design` revise
    /// cada pieza contra su hoja); `None` si no hubo.
    pub sheets: Option<crate::quality::SheetLayout>,
    undo: Vec<UndoEntry>,
    /// Último lote que se deshizo (para devolverlo si la app no lo acepta).
    last_undone: Option<UndoEntry>,
    log: Vec<ChangeNote>,
}

/// Qué hizo el último cambio local, para poder revertirlo si la app lo rechaza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastChange {
    Commit,
    Undo,
}

impl OpenDoc {
    /// El documento tal como se escribe en disco: con la cama y las hojas de esta sesión en
    /// `layout`, para que al reabrirlo no se pierdan.
    pub fn doc_for_save(&self) -> Document {
        let mut doc = self.doc.clone();
        doc.layout = Some(tlaku_doc::DocLayout {
            bed_mm: self.bed_mm,
            sheets: self.sheets.map(|l| tlaku_doc::SheetsRecord {
                size_mm: l.size_mm,
                count: l.count.map(|c| u32::try_from(c).unwrap_or(u32::MAX)),
            }),
        });
        doc
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn dirty(&self) -> bool {
        self.saved_revision != Some(self.revision)
    }

    /// Aplica un cambio ya calculado: guarda la copia para deshacer, sube la revisión y devuelve
    /// la nueva.
    pub fn commit(&mut self, new_doc: Document, label: &str) -> u64 {
        self.last_undone = None;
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
        let label = entry.label.clone();
        // Lo que se deshizo se recuerda con el documento que había justo antes de deshacer.
        self.last_undone = Some(UndoEntry {
            doc: std::mem::replace(&mut self.doc, entry.doc),
            label: entry.label,
        });
        let rev = self.bump(&format!("undo: {label}"));
        Some((label, rev))
    }

    /// Etiqueta del último cambio.
    pub fn last_label(&self) -> String {
        self.log.last().map(|n| n.label.clone()).unwrap_or_default()
    }

    /// Revierte un cambio local que la app no aceptó: deja el documento, la revisión y las pilas
    /// como estaban antes de ese cambio.
    pub fn rollback(&mut self, what: LastChange) {
        match what {
            LastChange::Commit => {
                if let Some(entry) = self.undo.pop() {
                    self.doc = entry.doc;
                    self.revision = self.revision.saturating_sub(1);
                    self.log.pop();
                }
            }
            LastChange::Undo => {
                if let Some(undone) = self.last_undone.take() {
                    // El documento actual es el de antes del lote: vuelve a la pila de deshacer.
                    let before = std::mem::replace(&mut self.doc, undone.doc);
                    self.undo.push(UndoEntry {
                        doc: before,
                        label: undone.label,
                    });
                    self.revision = self.revision.saturating_sub(1);
                    self.log.pop();
                }
            }
        }
    }

    /// Reemplaza el contenido por el que tiene la app (tras un conflicto o al vincular). Es un
    /// cambio de revisión; el historial de deshacer se borra porque ya no describe el diseño.
    pub fn replace_from_app(&mut self, doc: Document, path: Option<PathBuf>, note: &str) {
        self.doc = doc;
        self.path = path;
        self.undo.clear();
        self.last_undone = None;
        self.bump(note);
        self.saved_revision = self.path.as_ref().map(|_| self.revision);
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

/// Ajustes de agrupamiento de una segmentación de imagen (`tlaku_segment_image`), ya con los
/// valores por omisión aplicados.
#[derive(Debug, Clone, PartialEq)]
pub struct SegParams {
    pub clusters: u32,
    pub region_px: Option<[u32; 4]>,
    pub y_weight: f64,
    pub smooth_px: u32,
    pub min_region_px: Option<u32>,
}

/// La última segmentación de una imagen: sirve para que el segundo paso (las máscaras) repita los
/// mismos ajustes sin que la IA los vuelva a escribir. La segmentación es determinista, así que
/// con los mismos ajustes salen los mismos grupos.
#[derive(Debug, Clone)]
pub struct SegMemo {
    pub file: PathBuf,
    /// Tamaño y fecha del archivo: si cambió, la imagen ya no es la misma.
    pub stamp: Option<(u64, std::time::SystemTime)>,
    pub params: SegParams,
}

/// Cuántas imágenes recuerda el espacio de trabajo (la más antigua se olvida).
const MAX_SEG_MEMOS: usize = 16;

#[derive(Debug, Default)]
pub struct Workspace {
    docs: Vec<OpenDoc>,
    segments: Vec<SegMemo>,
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
    /// Ajustes de la última segmentación de esta imagen (`None` si no hay o el archivo cambió).
    pub fn last_segmentation(
        &self,
        file: &Path,
        stamp: Option<(u64, std::time::SystemTime)>,
    ) -> Option<SegParams> {
        self.segments
            .iter()
            .find(|m| m.file == file && m.stamp == stamp)
            .map(|m| m.params.clone())
    }

    pub fn remember_segmentation(
        &mut self,
        file: &Path,
        stamp: Option<(u64, std::time::SystemTime)>,
        params: SegParams,
    ) {
        self.segments.retain(|m| m.file != file);
        self.segments.push(SegMemo {
            file: file.to_path_buf(),
            stamp,
            params,
        });
        if self.segments.len() > MAX_SEG_MEMOS {
            self.segments.remove(0);
        }
    }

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
            linked: None,
            trace_memos: Vec::new(),
            sheets: None,
            undo: Vec::new(),
            last_undone: None,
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
