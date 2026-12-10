//! Modo en vivo: documentos vinculados a una pestaña de la app.
//!
//! Un documento vinculado es una copia local que sigue a una pestaña de Tlaku. Las herramientas que
//! modifican (`apply_ops`, `generate_part`, `trace_image`, `import_image`, `set_layer`, `undo`)
//! pasan por [`TlakuServer::edit_doc`]:
//!
//! 1. Se aplica el cambio en la copia local, como siempre.
//! 2. Si el documento está vinculado, se manda a la app (`apply_document` con la revisión de la
//!    pestaña en la que se basó el lote). La app lo registra como **una** entrada de historial.
//! 3. Si la app acepta, el cambio queda confirmado. Si responde `conflict` (el usuario cambió el
//!    diseño mientras tanto), o falla por otra causa, el cambio local **se revierte** y, en el
//!    conflicto, la copia se vuelve a leer de la app para que el agente vea lo que cambió.
//!
//! `undo` en un documento vinculado manda el estado anterior como un lote nuevo (la app lo ve como
//! «Agente: undo: …»): así sirve aunque el usuario haya hecho otros cambios, que se detectan como
//! conflicto en vez de pisarse.

use crate::bridge::{AppDocument, BridgeError, tab_text};
use crate::error::{ToolError, ToolResult};
use crate::server::TlakuServer;
use crate::state::{LastChange, Linked, OpenDoc};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tlaku_doc::Document;

/// Largo máximo de la etiqueta que se manda a la app.
const MAX_LABEL: usize = 80;

/// Documento de la app a un `Document` local (con las rutas de datos absolutas).
pub(crate) fn doc_from_app(app: &AppDocument) -> ToolResult<(Document, Option<PathBuf>)> {
    let text = serde_json::to_string(&app.document).map_err(|e| {
        ToolError::new(format!(
            "Tlaku sent a document this server cannot read: {e}"
        ))
    })?;
    let mut doc = Document::from_json(&text).map_err(|e| {
        ToolError::new(format!(
            "Tlaku sent a document this server cannot read: {e}. Update both to the same version."
        ))
    })?;
    let path = app.path.as_ref().map(PathBuf::from);
    if let Some(dir) = path.as_deref().and_then(Path::parent) {
        doc.absolutize_data_paths(dir);
    }
    Ok((doc, path))
}

/// El documento listo para `apply_document`: la forma en memoria de la app, con las rutas de datos
/// **absolutas** (la app solo las hace relativas al guardar en disco; si llegaran relativas, la
/// pestaña quedaría con rutas rotas).
fn doc_to_value(doc: &Document, _path: Option<&Path>) -> ToolResult<Value> {
    let text = doc.to_json()?;
    serde_json::from_str(&text)
        .map_err(|e| ToolError::new(format!("Cannot serialize the document: {e}")))
}

/// Etiqueta corta para la app (ella agrega «Agente: »).
fn app_label(label: &str) -> String {
    let l = label.trim().strip_prefix("Agent:").unwrap_or(label).trim();
    let l: String = l.chars().take(MAX_LABEL).collect();
    if l.is_empty() { "edit".to_string() } else { l }
}

/// Lo que se necesita para mandar un cambio y, si hace falta, revertirlo.
struct Pending {
    link: Linked,
    doc: Document,
    path: Option<PathBuf>,
    label: String,
    what: LastChange,
}

impl TlakuServer {
    /// Ejecuta un cambio sobre el documento `doc_id` y, si está vinculado a la app, lo confirma
    /// allí (ver el comentario del módulo). `f` debe cambiar el documento con `OpenDoc::commit` o
    /// `OpenDoc::undo` como último paso.
    pub(crate) async fn edit_doc<R>(
        &self,
        doc_id: &str,
        f: impl FnOnce(&mut OpenDoc) -> ToolResult<R>,
    ) -> ToolResult<R> {
        // Un cambio vinculado a la vez: mientras se espera a la app, nadie más toca la copia.
        let _gate = self.shared.edit_gate.lock().await;
        let (result, pending) = {
            let mut ws = self
                .shared
                .workspace
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let d = ws.get_mut(doc_id)?;
            let Some(link) = d.linked.clone() else {
                return f(d);
            };
            let (revision, depth) = (d.revision, d.undo_depth());
            let result = f(d)?;
            if d.revision == revision {
                // Nada cambió (simulacro, sin diferencias): no hay nada que mandar.
                return Ok(result);
            }
            let what = if d.undo_depth() < depth {
                LastChange::Undo
            } else {
                LastChange::Commit
            };
            let pending = Pending {
                link,
                doc: d.doc.clone(),
                path: d.path.clone(),
                label: d.last_label(),
                what,
            };
            (result, pending)
        };

        let outcome: Result<u64, Failure> = async {
            let value =
                doc_to_value(&pending.doc, pending.path.as_deref()).map_err(Failure::Local)?;
            self.shared
                .bridge
                .apply_document(
                    &pending.link.tab_id,
                    pending.link.app_revision,
                    value,
                    &app_label(&pending.label),
                )
                .await
                .map_err(Failure::Bridge)
        }
        .await;

        let failure = {
            let mut ws = self
                .shared
                .workspace
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let d = ws.get_mut(doc_id)?;
            match outcome {
                Ok(new_revision) => {
                    if let Some(l) = d.linked.as_mut() {
                        l.app_revision = new_revision;
                    }
                    return Ok(result);
                }
                Err(failure) => {
                    d.rollback(pending.what);
                    failure
                }
            }
        };
        Err(self.explain_failure(doc_id, &pending.link, failure).await)
    }

    /// Mensaje para el agente cuando la app no aceptó el cambio (que ya se revirtió aquí). En un
    /// conflicto vuelve a leer el documento de la app.
    async fn explain_failure(&self, doc_id: &str, link: &Linked, failure: Failure) -> ToolError {
        let err = match failure {
            Failure::Local(e) => return e,
            Failure::Bridge(e) => e,
        };
        if err.code() == Some("not_found") {
            // La pestaña se cerró, o Tlaku se reinició (los ids de pestaña no sobreviven).
            return ToolError::new(format!(
                "The Tlaku tab this document followed ({}) no longer exists: it was closed or the app was restarted. \
                 Your change was NOT applied: {doc_id} keeps its previous state and can no longer be sent to the app. \
                 Use tlaku_app_status to see the open tabs and open one with tlaku_open_document (app: true).",
                tab_text(&link.tab_id)
            ));
        }
        if !err.is_conflict() {
            return ToolError::new(format!(
                "{} Your change was NOT applied: {doc_id} keeps its previous state.",
                err.message()
            ));
        }
        let refreshed = self.refresh_from_app(doc_id, link).await;
        let tab = if link.tab_name.is_empty() {
            tab_text(&link.tab_id)
        } else {
            format!("'{}'", link.tab_name)
        };
        match refreshed {
            Ok((revision, app_revision)) => ToolError::new(format!(
                "Conflict: the user changed the design in Tlaku (tab {tab}) while you were working, so your change was NOT applied. \
                 {doc_id} was refreshed from the app: it is now at revision {revision} (app revision {app_revision}). \
                 Re-read it (tlaku_list_objects, tlaku_render_view), adapt your batch to what the user changed and send it again."
            )),
            Err(e) => ToolError::new(format!(
                "Conflict: the user changed the design in Tlaku (tab {tab}{}) while you were working, so your change was NOT applied. \
                 It was not possible to refresh {doc_id} from the app ({}). Open the tab again with tlaku_open_document (app: true).",
                err.current_revision()
                    .map_or(String::new(), |r| format!(", now at app revision {r}")),
                e.message()
            )),
        }
    }

    /// Vuelve a leer la pestaña vinculada y la deja como contenido de `doc_id`. Devuelve la
    /// revisión local nueva y la de la app.
    async fn refresh_from_app(&self, doc_id: &str, link: &Linked) -> ToolResult<(u64, u64)> {
        let app = self.shared.bridge.get_document(Some(&link.tab_id)).await?;
        let (doc, path) = doc_from_app(&app)?;
        let mut ws = self
            .shared
            .workspace
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let d = ws.get_mut(doc_id)?;
        d.replace_from_app(doc, path, "app: changed by the user");
        d.linked = Some(Linked {
            tab_id: app.tab_id.clone(),
            tab_name: app.name.clone(),
            app_revision: app.revision,
        });
        Ok((d.revision, app.revision))
    }
}

/// Por qué no se pudo confirmar un cambio en la app.
enum Failure {
    /// No se pudo preparar el documento.
    Local(ToolError),
    /// La app o la conexión fallaron.
    Bridge(BridgeError),
}
