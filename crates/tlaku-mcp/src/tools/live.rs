//! Modo en vivo: estado de la app y abrir diseños en ella.
//!
//! `tlaku_open_document` con `app: true` (en `document.rs`) vincula un documento a una pestaña;
//! aquí están `tlaku_app_status` y `tlaku_open_in_app`. Ninguna toca la máquina: el puente de la
//! app solo reemplaza documentos, abre archivos y trae la ventana al frente.

use super::{finish, reply};
use crate::bridge::{BridgeError, Decision, TabStatus, tab_text};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::project;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Extensiones que `tlaku_open_in_app` deja abrir (las que sabe importar la app).
const OPEN_EXTS: &[&str] = &["tlaku", "svg", "dxf", "pdf", "ai", "lbrn", "lbrn2"];

/// La pestaña de la app a la que sigue un documento.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LinkedInfo {
    /// Tab id in the Tlaku app.
    pub tab_id: String,
    /// Tab name.
    pub tab_name: String,
    /// Revision of the tab in the app after the last exchange (not the same number as the
    /// document's own `revision`).
    pub app_revision: u64,
    /// Proposal mode: your edits stay local until tlaku_propose_in_app (the user approves them).
    pub proposal_mode: bool,
}

impl LinkedInfo {
    pub(crate) fn of(l: &crate::state::Linked) -> Self {
        Self {
            tab_id: tab_text(&l.tab_id),
            tab_name: l.tab_name.clone(),
            app_revision: l.app_revision,
            proposal_mode: l.propose,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// app_status
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppStatusInput {}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TabInfo {
    /// Tab id: pass it as tab_id to tlaku_open_document (app: true).
    pub tab_id: String,
    pub name: String,
    /// File of the tab, if it was saved or opened from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Revision of the tab in the app; it goes up with every change (also the user's).
    pub revision: u64,
    /// The tab the user is looking at.
    pub active: bool,
    /// A job is running from this tab: it cannot be changed until it ends.
    pub job_running: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AppStatusOutput {
    /// Tlaku is open and its live connection is on.
    pub live: bool,
    /// Why it is not live, and what to do (absent when live).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Open tabs of the app (empty when not live).
    pub tabs: Vec<TabInfo>,
}

fn tab_info(t: &TabStatus) -> TabInfo {
    TabInfo {
        tab_id: tab_text(&t.tab_id),
        name: t.name.clone(),
        path: t.path.clone(),
        revision: t.revision,
        active: t.active,
        job_running: t.job_running,
    }
}

// ---------------------------------------------------------------------------------------------
// open_in_app
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenInAppInput {
    /// A document from tlaku_open_document to show in the app. It is saved first if it has
    /// unsaved changes. Give doc_id OR path.
    pub doc_id: Option<String>,
    /// A file inside an allowed folder to open in a new tab (.tlaku, .svg, .dxf, .pdf, .ai,
    /// .lbrn). Give doc_id OR path.
    pub path: Option<String>,
    /// Only with doc_id, when the document was never saved: the .tlaku file to save it to, inside
    /// an allowed folder. Default: a new file in the first allowed folder.
    pub save_as: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OpenInAppOutput {
    /// File that was opened in the app (absent when the document was already live in a tab).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Tab where the design is open in the app.
    pub tab_id: String,
    /// The document was saved to `path` before opening.
    pub saved: bool,
    /// The window was brought to the front.
    pub focused: bool,
    /// What to do next, if anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// propose_in_app
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeInput {
    /// Document opened with tlaku_open_document (app: true, propose: true).
    pub doc_id: String,
    /// Short description of the change, shown to the user and in the app's history ("Agent: ...").
    /// Default: the label of your last batch.
    pub label: Option<String>,
    /// Seconds to wait for the user's decision, 5 to 600 (default 120). After that the proposal
    /// expires and nothing changes.
    pub wait_s: Option<u64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ProposeOutput {
    pub doc_id: String,
    /// `applied` (the app now has this design), `discarded` (the user said no) or `expired`
    /// (no decision in time, or the user changed the design meanwhile). In the last two cases
    /// the local copy was reset to the app's current design.
    pub decision: String,
    /// Revision of the local document after this.
    pub revision: u64,
    /// Revision of the tab in the app after this.
    pub app_revision: u64,
    /// What happened and what to do next.
    pub note: String,
}

// ---------------------------------------------------------------------------------------------
// decide_proposal (solo la vista de MCP Apps)
// ---------------------------------------------------------------------------------------------

/// Lo que el usuario eligió en la vista del chat.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DecideChoice {
    /// Apply the proposal: the app takes the proposed design.
    Apply,
    /// Discard the proposal: nothing changes.
    Discard,
}

impl DecideChoice {
    fn as_str(self) -> &'static str {
        match self {
            Self::Apply => "apply",
            Self::Discard => "discard",
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecideInput {
    /// Document of the open proposal (the doc_id that tlaku_propose_in_app was called with).
    pub doc_id: String,
    /// The user's choice: apply or discard.
    pub decision: DecideChoice,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DecideOutput {
    pub doc_id: String,
    /// `applied` or `discarded`.
    pub decision: String,
    /// Revision of the tab in the app after applying (absent when discarded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_revision: Option<u64>,
}

#[tool_router(router = live_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_app_status",
        description = "Is the Tlaku desktop app open with its live connection on, and which tabs does it have? Returns each tab's \
id, name, file, revision, whether it is the active one and whether a running task blocks it. Use it first to choose between \
live mode (tlaku_open_document with app: true edits the design the user is looking at) and file mode. It does not fail \
when the app is closed: live is false and note says what to do.",
        input_schema = schema_of::<AppStatusInput>(),
        output_schema = schema_of::<AppStatusOutput>(),
        annotations(
            title = "Tlaku app status",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn app_status(
        &self,
        Parameters(_): Parameters<AppStatusInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(
            async {
                let out = match self.shared.bridge.status().await {
                    Ok(s) if s.live_enabled => AppStatusOutput {
                        live: true,
                        note: None,
                        tabs: s.tabs.iter().map(tab_info).collect(),
                    },
                    Ok(_) => AppStatusOutput {
                        live: false,
                        note: Some(
                            BridgeError::Remote {
                                code: "live_disabled".into(),
                                message: String::new(),
                                data: None,
                            }
                            .message(),
                        ),
                        tabs: Vec::new(),
                    },
                    Err(e @ (BridgeError::NotRunning | BridgeError::Remote { .. })) => {
                        AppStatusOutput {
                            live: false,
                            note: Some(e.message()),
                            tabs: Vec::new(),
                        }
                    }
                    Err(e) => return Err(e.tool_error()),
                };
                let summary = if out.live {
                    if out.tabs.is_empty() {
                        "Tlaku is open and live, with no tabs.".to_string()
                    } else {
                        let tabs: Vec<String> = out
                            .tabs
                            .iter()
                            .map(|t| {
                                format!(
                                    "{}: '{}' rev {}{}{}{}",
                                    t.tab_id,
                                    t.name,
                                    t.revision,
                                    t.path.as_ref().map_or(String::new(), |p| format!(" ({p})")),
                                    if t.active { " [active]" } else { "" },
                                    if t.job_running { " [task running]" } else { "" }
                                )
                            })
                            .collect();
                        format!("Tlaku is open and live. Tabs: {}.", tabs.join("; "))
                    }
                } else {
                    format!("Not live. {}", out.note.as_deref().unwrap_or_default())
                };
                reply(summary, &out)
            }
            .await,
        )
    }

    #[tool(
        name = "tlaku_propose_in_app",
        description = "Proposal mode: send your local design to the Tlaku app for the user to approve. Use it on a document opened with \
tlaku_open_document (app: true, propose: true): your edits stay in your copy until now. The app comes to the front and shows the \
current design next to yours (new or changed shapes highlighted) with Apply and Discard buttons, and this call WAITS for the \
decision (up to wait_s seconds, default 120, max 600; it blocks the connection with the app meanwhile, so do not call other app \
tools at the same time). Returns decision: applied (the app has your design as one undoable step), discarded (the user said no: \
your copy is reset to the app's design; ask what they want) or expired (no answer in time, or the user changed the design \
meanwhile: copy reset too). A discarded or expired proposal changes nothing in the app. Nothing here touches the machine. Fails \
if the app is closed, the live connection is off, the tab is busy with a running job, or there is nothing to propose.",
        input_schema = schema_of::<ProposeInput>(),
        output_schema = schema_of::<ProposeOutput>(),
        annotations(
            title = "Propose the design to the user in the Tlaku app",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn propose_in_app(
        &self,
        Parameters(input): Parameters<ProposeInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(
            async {
                let p = self
                    .propose_in_app_impl(&input.doc_id, input.label.as_deref(), input.wait_s)
                    .await?;
                let summary = format!("Proposal {}. {}", p.decision, p.note);
                reply(
                    summary,
                    &ProposeOutput {
                        doc_id: input.doc_id.clone(),
                        decision: p.decision.to_string(),
                        revision: p.revision,
                        app_revision: p.app_revision,
                        note: p.note,
                    },
                )
            }
            .await,
        )
    }

    #[tool(
        name = "tlaku_decide_proposal",
        description = "FOR THE APP VIEW ONLY, NOT FOR THE MODEL: the Apply and Discard buttons of the proposal card that Tlaku shows in the chat \
(MCP Apps) call this to send the USER's decision about the proposal that tlaku_propose_in_app has open. Never call it yourself: \
approving or rejecting a proposal is the user's choice. Applies or discards the open proposal of the document's tab in the Tlaku app; \
the waiting tlaku_propose_in_app call then returns the same decision. Fails if there is no open proposal (it was decided in the Tlaku \
window or expired), if a job is running in that tab, or if the design changed meanwhile.",
        input_schema = schema_of::<DecideInput>(),
        output_schema = schema_of::<DecideOutput>(),
        annotations(
            title = "Decide the proposal (chat view)",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn decide_proposal(
        &self,
        Parameters(input): Parameters<DecideInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.decide_proposal_impl(&input).await)
    }

    #[tool(
        name = "tlaku_open_in_app",
        description = "Show a design in the open Tlaku app and bring its window to the front, so the user can look at it. With doc_id: \
if that document is live (opened with app: true) it is already in a tab, so it only focuses the window; otherwise it saves the \
document as a .tlaku file (inside an allowed folder; it uses save_as, or the document's own file, or a new file in the first \
allowed folder) and opens that file in a new tab. With path: opens a file from an allowed folder. A document opened this way is \
a separate copy in the app: to keep editing live, open that tab with tlaku_open_document (app: true, tab_id). Fails with a \
clear message if the app is not open or its live connection is off.",
        input_schema = schema_of::<OpenInAppInput>(),
        output_schema = schema_of::<OpenInAppOutput>(),
        annotations(
            title = "Open a design in the Tlaku app",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn open_in_app(
        &self,
        Parameters(input): Parameters<OpenInAppInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.open_in_app_impl(&input).await)
    }
}

impl TlakuServer {
    /// La decisión del usuario desde la vista del chat. No toma la compuerta de edición (la
    /// tiene la propuesta que espera) y va por otra conexión del puente. La copia local la
    /// actualiza la propia llamada de `tlaku_propose_in_app` cuando recibe la decisión.
    async fn decide_proposal_impl(&self, input: &DecideInput) -> ToolResult<CallToolResult> {
        let link = self.with_doc(&input.doc_id, |d| Ok(d.linked.clone()))?;
        let Some(link) = link.filter(|l| l.propose) else {
            fail!(
                "{} has no proposal in proposal mode: it is not linked to a Tlaku tab with propose: true.",
                input.doc_id
            );
        };
        let decision = self
            .shared
            .bridge
            .decide_proposal(&link.tab_id, input.decision.as_str())
            .await
            .map_err(|e| match &e {
                BridgeError::Remote { code, .. } => match code.as_str() {
                    "no_proposal" => ToolError::new(
                        "That tab has no open proposal: it was already decided in the Tlaku window, or it expired. Nothing was changed.",
                    ),
                    "busy" => ToolError::new(
                        "A job is running from that tab, so the proposal cannot be applied now. Nothing was changed: finish or stop the job in Tlaku, then try again (or discard).",
                    ),
                    "conflict" => ToolError::new(
                        "The design changed while the proposal was open, so it expired. Nothing was changed.",
                    ),
                    "bad_request" => ToolError::new(format!(
                        "Tlaku rejected the decision: {}",
                        e.message()
                    )),
                    _ => e.tool_error(),
                },
                _ => e.tool_error(),
            })?;
        let (name, app_revision) = match decision {
            Decision::Applied { revision } => ("applied", Some(revision)),
            _ => ("discarded", None),
        };
        reply(
            format!("Decision sent: proposal {name}."),
            &DecideOutput {
                doc_id: input.doc_id.clone(),
                decision: name.to_string(),
                app_revision,
            },
        )
    }

    async fn open_in_app_impl(&self, input: &OpenInAppInput) -> ToolResult<CallToolResult> {
        let bridge = &self.shared.bridge;
        match (&input.doc_id, &input.path) {
            (Some(_), Some(_)) | (None, None) => {
                fail!(
                    "Give exactly one of doc_id (an open document) or path (a file in an allowed folder)."
                )
            }
            (None, Some(_)) if input.save_as.is_some() => {
                fail!("save_as only applies together with doc_id.")
            }
            _ => {}
        }
        // Antes de tocar el disco: ¿está la app? Así un archivo no se guarda para nada.
        bridge.status().await?;

        // Documento ya vinculado: solo se trae la ventana al frente.
        if let Some(doc_id) = &input.doc_id {
            let linked = self.with_doc(doc_id, |d| Ok(d.linked.clone()))?;
            if let Some(l) = linked {
                bridge.focus().await?;
                let out = OpenInAppOutput {
                    path: None,
                    tab_id: tab_text(&l.tab_id),
                    saved: false,
                    focused: true,
                    note: Some(
                        "The document is already live in that tab; every change you apply shows up there."
                            .to_string(),
                    ),
                };
                return reply(
                    format!(
                        "{doc_id} is already live in tab {}; brought Tlaku to the front.",
                        out.tab_id
                    ),
                    &out,
                );
            }
        }

        let (file, saved) = match (&input.doc_id, &input.path) {
            (Some(doc_id), None) => self.save_for_app(doc_id, input.save_as.as_deref())?,
            (None, Some(raw)) => (self.shared.allowed.resolve_read(raw, OPEN_EXTS)?, false),
            _ => unreachable!("comprobado arriba"),
        };
        let tab = bridge.open_path(&file).await?;
        let focused = bridge.focus().await.is_ok();
        let out = OpenInAppOutput {
            path: Some(file.display().to_string()),
            tab_id: tab_text(&tab),
            saved,
            focused,
            note: input.doc_id.as_ref().map(|_| {
                "The app opened a separate copy. To keep editing it live, call tlaku_open_document with app: true and this tab_id."
                    .to_string()
            }),
        };
        reply(
            format!(
                "Opened {} in Tlaku (tab {}){}.",
                file.display(),
                out.tab_id,
                if saved { " after saving it" } else { "" }
            ),
            &out,
        )
    }

    /// Guarda el documento si hace falta y devuelve el archivo que debe abrir la app.
    fn save_for_app(
        &self,
        doc_id: &str,
        save_as: Option<&str>,
    ) -> ToolResult<(std::path::PathBuf, bool)> {
        self.with_doc(doc_id, |d| {
            if let (Some(p), None) = (&d.path, save_as)
                && !d.dirty()
                && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tlaku"))
            {
                return Ok((p.clone(), false));
            }
            let target = match (save_as, &d.path) {
                (Some(raw), _) => self.shared.allowed.resolve_write(raw, &["tlaku"], false)?,
                // Mismo archivo del documento: ya estaba dentro de una carpeta permitida.
                (None, Some(p)) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tlaku")) => {
                    p.clone()
                }
                (None, _) => {
                    self.shared
                        .allowed
                        .resolve_write(&format!("tlaku-{}.tlaku", d.id), &["tlaku"], false)
                        .map_err(|e| {
                            ToolError::new(format!(
                                "{} Opening a document in the app needs a .tlaku file: pass save_as inside an allowed folder, \
                                 or ask the user to start the server with --allow-dir.",
                                e.message()
                            ))
                        })?
                }
            };
            project::save(&target, &d.doc_for_save())?;
            d.path = Some(target.clone());
            d.saved_revision = Some(d.revision);
            Ok((target, true))
        })
    }
}
