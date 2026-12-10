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
//! **Modo propuesta** (`tlaku_open_document` con `app: true, propose: true`): los cambios se quedan en
//! la copia local (no pasan por los pasos 2 y 3 de arriba) y `tlaku_propose_in_app` manda el
//! documento entero como propuesta: la app la muestra con Aplicar / Descartar y devuelve la decisión
//! ([`TlakuServer::propose_in_app_impl`]). Si se aplica, la copia local ya es la de la app; si se descarta
//! o caduca, la copia vuelve a ser la de la app.
//!
//! `undo` en un documento vinculado manda el estado anterior como un lote nuevo (la app lo ve como
//! «Agente: undo: …»): así sirve aunque el usuario haya hecho otros cambios, que se detectan como
//! conflicto en vez de pisarse.

use crate::bridge::{AppDocument, BridgeError, Decision, PROPOSE_DEFAULT_S, tab_text};
use crate::error::{ToolError, ToolResult};
use crate::fail;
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
            // Sin vínculo, o en modo propuesta, el cambio se queda en la copia local.
            let Some(link) = d.linked.clone().filter(|l| !l.propose) else {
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

    /// Modo propuesta: manda el documento vinculado (`propose: true`) a la app como propuesta y
    /// espera la decisión del usuario. Ver el comentario del módulo.
    pub(crate) async fn propose_in_app_impl(
        &self,
        doc_id: &str,
        label: Option<&str>,
        wait_s: Option<u64>,
    ) -> ToolResult<Proposed> {
        // Una propuesta a la vez, y mientras se espera nadie más toca la copia.
        let _gate = self.shared.edit_gate.lock().await;
        let (link, value, label) = {
            let mut ws = self
                .shared
                .workspace
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let d = ws.get_mut(doc_id)?;
            let Some(link) = d.linked.clone() else {
                fail!(
                    "{doc_id} is not linked to a Tlaku tab. Open it with tlaku_open_document (app: true, propose: true) first."
                );
            };
            if !link.propose {
                fail!(
                    "{doc_id} is in live mode: every change you apply already reaches the app, there is nothing to propose. \
                     To let the user review changes first, open the tab again with tlaku_open_document (app: true, propose: true)."
                );
            }
            if d.revision == link.synced_revision {
                fail!(
                    "Nothing to propose: {doc_id} has no changes since it was read from the app (or since the last proposal). Make your changes first."
                );
            }
            let value = doc_to_value(&d.doc, d.path.as_deref())?;
            let label = match label.map(str::trim).filter(|l| !l.is_empty()) {
                Some(l) => app_label(l),
                None => app_label(&d.last_label()),
            };
            (link, value, label)
        };
        // Para que el usuario vea la propuesta aunque esté en otra ventana (si falla, no importa).
        let _ = self.shared.bridge.focus().await;
        let decision = self
            .shared
            .bridge
            .propose_document(
                &link.tab_id,
                link.app_revision,
                value,
                &label,
                wait_s.unwrap_or(PROPOSE_DEFAULT_S),
            )
            .await;
        match decision {
            Ok(Decision::Applied { revision }) => {
                let mut ws = self
                    .shared
                    .workspace
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let d = ws.get_mut(doc_id)?;
                let synced = d.revision;
                if let Some(l) = d.linked.as_mut() {
                    l.app_revision = revision;
                    l.synced_revision = synced;
                }
                Ok(Proposed {
                    decision: "applied",
                    revision: d.revision,
                    app_revision: revision,
                    note: "The user applied your proposal: the app now has exactly this design (one undoable step in its history). \
                           You can keep editing and propose again."
                        .to_string(),
                })
            }
            Ok(other) => {
                let (decision, why) = match other {
                    Decision::Discarded => (
                        "discarded",
                        "The user discarded your proposal; nothing changed in the app.",
                    ),
                    _ => (
                        "expired",
                        "The proposal expired: the user did not decide in time, or changed the design (or closed the tab) while it was open. \
                         Nothing changed in the app.",
                    ),
                };
                let (revision, app_revision) =
                    self.refresh_from_app(doc_id, &link).await.map_err(|e| {
                        ToolError::new(format!(
                            "{why} It was not possible to refresh {doc_id} from the app ({}). Open the tab again with tlaku_open_document (app: true, propose: true).",
                            e.message()
                        ))
                    })?;
                Ok(Proposed {
                    decision,
                    revision,
                    app_revision,
                    note: format!(
                        "{why} Your local copy {doc_id} was reset to the app's current design (revision {revision}, app revision {app_revision}), \
                         so your discarded edits are gone from it. Ask the user what they would prefer, or re-read the design and propose something different."
                    ),
                })
            }
            Err(e) => Err(self.explain_proposal_failure(doc_id, &link, e).await),
        }
    }

    /// Mensaje para el agente cuando la propuesta no llegó a decidirse. La copia local conserva sus
    /// ediciones salvo en un conflicto, donde se vuelve a leer la app.
    async fn explain_proposal_failure(
        &self,
        doc_id: &str,
        link: &Linked,
        err: BridgeError,
    ) -> ToolError {
        match &err {
            BridgeError::Remote { code, .. } if code == "conflict" || code == "not_found" => {
                self.explain_failure(doc_id, link, Failure::Bridge(err))
                    .await
            }
            BridgeError::Io(_) | BridgeError::Timeout(_) => ToolError::new(format!(
                "The connection with Tlaku was lost or timed out while waiting for the user's decision ({}). The outcome is unknown: \
                 check the tab with tlaku_app_status and re-read it with tlaku_open_document (app: true, propose: true). \
                 {doc_id} still has your local edits.",
                err.message()
            )),
            _ => ToolError::new(format!(
                "{} Your proposal was NOT applied; {doc_id} keeps your local edits, so you can propose again.",
                err.message()
            )),
        }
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
        let propose = d.linked.as_ref().is_some_and(|l| l.propose);
        d.linked = Some(Linked {
            tab_id: app.tab_id.clone(),
            tab_name: app.name.clone(),
            app_revision: app.revision,
            propose,
            synced_revision: d.revision,
        });
        Ok((d.revision, app.revision))
    }
}

/// Resultado de una propuesta que el usuario decidió (o que caducó).
pub(crate) struct Proposed {
    /// `applied`, `discarded` o `expired`.
    pub decision: &'static str,
    /// Revisión local del documento tras la propuesta.
    pub revision: u64,
    /// Revisión de la pestaña en la app tras la propuesta.
    pub app_revision: u64,
    /// Qué pasó y qué hacer ahora.
    pub note: String,
}

/// Por qué no se pudo confirmar un cambio en la app.
enum Failure {
    /// No se pudo preparar el documento.
    Local(ToolError),
    /// La app o la conexión fallaron.
    Bridge(BridgeError),
}
