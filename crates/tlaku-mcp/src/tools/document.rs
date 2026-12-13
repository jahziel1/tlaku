//! Documentos: abrir o crear, resumen, guardar, exportar y deshacer.

use super::live::LinkedInfo;
use super::{finish, reply};
use crate::describe::{BBox, LayerInfo, doc_bbox, fmt_bbox, layer_infos};
use crate::error::{ToolError, ToolResult};
use crate::fail;
use crate::layers::default_layers;
use crate::project;
use crate::quality::SheetLayout;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use crate::state::DEFAULT_BED_MM;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tlaku_doc::Document;
use tlaku_export::{DxfOptions, PdfOptions, PngOptions, SvgOptions};

/// Extensiones que `tlaku_open_document` sabe abrir.
const OPEN_EXTS: &[&str] = &["tlaku", "svg", "dxf", "pdf", "ai", "lbrn", "lbrn2"];

// ---------------------------------------------------------------------------------------------
// open_document
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenInput {
    /// File to open, inside an allowed folder: `.tlaku` project, or an `.svg`, `.dxf`, `.pdf`,
    /// `.ai` or `.lbrn`/`.lbrn2` drawing to import. Omit it to create an empty document with
    /// two layers (cut and engrave).
    pub path: Option<String>,
    /// Bed size `[width, height]` in mm. Default `[400, 400]`. It frames the render and tells you
    /// what does not fit; it is not stored in the file.
    pub bed_mm: Option<[f64; 2]>,
    /// Live mode: open a tab of the running Tlaku app instead of a file (not with path). Every
    /// batch you apply is also sent to the app as one undoable step; conflicts are reported.
    /// Check tlaku_app_status first. Default false.
    pub app: Option<bool>,
    /// With app: true: keep your edits local until tlaku_propose_in_app shows them in the app
    /// with Apply / Discard. Use it when the user wants to review first. Default false.
    pub propose: Option<bool>,
    /// With app: id of the tab to open (from tlaku_app_status). Default: the active tab.
    pub tab_id: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OpenOutput {
    /// Identifier to pass to every other tool.
    pub doc_id: String,
    /// Starts at 0 and goes up with each change.
    pub revision: u64,
    /// `new` (empty document), `tlaku` (project file), `import` (SVG, DXF, PDF, LBRN) or `app`
    /// (a tab of the running Tlaku app).
    pub source: String,
    /// The app tab this document follows (live mode only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<LinkedInfo>,
    /// File that was opened, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub bed_mm: [f64; 2],
    pub object_count: usize,
    pub layers: Vec<LayerInfo>,
    /// Bounding box of everything, `[x_min, y_min, x_max, y_max]` mm; absent if empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    pub warnings: Vec<String>,
}

fn check_bed(bed: Option<[f64; 2]>) -> ToolResult<[f64; 2]> {
    let bed = bed.unwrap_or(DEFAULT_BED_MM);
    if bed
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0 || *v > 100_000.0)
    {
        fail!(
            "bed_mm must be [width, height] in mm, each above 0 and at most 100000 (got {bed:?})."
        );
    }
    Ok(bed)
}

// ---------------------------------------------------------------------------------------------
// doc_info
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocIdInput {
    /// Document id from tlaku_open_document.
    pub doc_id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DocInfoOutput {
    pub doc_id: String,
    pub revision: u64,
    /// Units of every number: always `mm`.
    pub units: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub bed_mm: [f64; 2],
    pub object_count: usize,
    pub layers: Vec<LayerInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Changed since it was opened or last saved.
    pub unsaved_changes: bool,
    /// How many batches tlaku_undo can still revert.
    pub undo_depth: usize,
    /// The app tab this document follows (live mode only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<LinkedInfo>,
}

pub(crate) fn layers_text(layers: &[LayerInfo]) -> String {
    if layers.is_empty() {
        return "no layers".to_string();
    }
    layers
        .iter()
        .map(|l| {
            format!(
                "{}: '{}' {} {} {} mm/min {}% x{} ({} obj)",
                l.index, l.name, l.color, l.mode, l.speed_mm_min, l.power_pct, l.passes, l.objects
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn bbox_text(b: Option<BBox>) -> String {
    b.map_or_else(|| "empty".to_string(), |b| fmt_bbox(&b))
}

// ---------------------------------------------------------------------------------------------
// save_as / export / undo
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveAsInput {
    pub doc_id: String,
    /// Destination `.tlaku` file inside an allowed folder. The folder must already exist.
    pub path: String,
    /// Replace the file if it exists. Default false.
    pub overwrite: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveAsOutput {
    pub doc_id: String,
    pub revision: u64,
    pub path: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Svg,
    Dxf,
    Pdf,
    Png,
}

impl ExportFormat {
    fn from_path(path: &str) -> Option<Self> {
        let ext = std::path::Path::new(path)
            .extension()?
            .to_str()?
            .to_ascii_lowercase();
        Some(match ext.as_str() {
            "svg" => Self::Svg,
            "dxf" => Self::Dxf,
            "pdf" => Self::Pdf,
            "png" => Self::Png,
            _ => return None,
        })
    }

    fn ext(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Dxf => "dxf",
            Self::Pdf => "pdf",
            Self::Png => "png",
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportInput {
    pub doc_id: String,
    /// Destination file inside an allowed folder; its extension (`.svg`, `.dxf`, `.pdf`, `.png`)
    /// picks the format unless format is given.
    pub path: String,
    /// Format; default: from the file extension.
    pub format: Option<ExportFormat>,
    /// Export only these object or group ids. Default: everything visible.
    pub ids: Option<Vec<String>>,
    /// PNG resolution in dots per inch (default 300, 10 to 1200).
    pub dpi: Option<f64>,
    /// SVG: keep document coordinates instead of fitting the page to the design. Default false.
    pub keep_position: Option<bool>,
    /// Replace the file if it exists. Default false.
    pub overwrite: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ExportOutput {
    pub doc_id: String,
    pub revision: u64,
    pub path: String,
    pub format: ExportFormat,
    pub bytes: usize,
    /// Page or canvas size `[width, height]` in mm.
    pub size_mm: [f64; 2],
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UndoOutput {
    pub doc_id: String,
    /// New revision (undoing is also a change, so the number goes up).
    pub revision: u64,
    /// Label of the batch that was reverted.
    pub undone: String,
    /// Batches that can still be undone.
    pub undo_depth: usize,
}

/// Ids de grupo u objeto de una selección, ya validados contra el documento.
pub(crate) fn selection(doc: &Document, ids: &[String]) -> ToolResult<Vec<String>> {
    Ok(super::select(doc, ids)?
        .into_iter()
        .map(|i| doc.objects[i].id.clone())
        .collect())
}

impl TlakuServer {
    /// Con `app: true`, el documento de la pestaña pedida (o la activa) de la app abierta.
    async fn read_app_tab(
        &self,
        input: &OpenInput,
    ) -> ToolResult<Option<crate::bridge::AppDocument>> {
        if !input.app.unwrap_or(false) {
            if input.tab_id.is_some() {
                fail!("tab_id only applies with app: true.");
            }
            if input.propose.is_some() {
                fail!("propose only applies with app: true.");
            }
            return Ok(None);
        }
        if input.path.is_some() {
            fail!("Give either path (file mode) or app: true (live mode), not both.");
        }
        let bridge = &self.shared.bridge;
        let tab = match &input.tab_id {
            Some(wanted) => Some(bridge.resolve_tab(wanted).await?.tab_id),
            None => None,
        };
        Ok(Some(bridge.get_document(tab.as_ref()).await?))
    }
}

#[tool_router(router = document_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_open_document",
        description = "Open a design document and get its doc_id, or create an empty one. Opens a .tlaku \
project or imports an .svg, .dxf, .pdf, .ai or .lbrn file from an allowed folder; with no path it creates an \
empty document with a cut layer and an engrave layer. With app: true it loads the design of a tab of the running \
Tlaku app (live mode; see tlaku_app_status) and links the document to that tab: the edits you make are applied there \
too, or, with propose: true, kept local until you send them with tlaku_propose_in_app for the user to approve. Documents live in memory: use tlaku_save_as to write them. Units are mm, origin bottom-left, Y up.",
        input_schema = schema_of::<OpenInput>(),
        output_schema = schema_of::<OpenOutput>(),
        annotations(
            title = "Open or create a document",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn open_document(
        &self,
        Parameters(input): Parameters<OpenInput>,
    ) -> Result<CallToolResult, ErrorData> {
        // Modo en vivo: se lee la pestaña de la app antes de tomar el bloqueo del espacio de trabajo.
        let app_doc = match self.read_app_tab(&input).await {
            Ok(d) => d,
            Err(e) => return finish(Err(e)),
        };
        finish((|| {
            check_bed(input.bed_mm)?;
            let mut warnings = Vec::new();
            let mut linked = None;
            let (doc, path, source) = match (&input.path, &app_doc) {
                (_, Some(app)) => {
                    let (doc, path) = crate::live::doc_from_app(app)?;
                    linked = Some(crate::state::Linked {
                        tab_id: app.tab_id.clone(),
                        tab_name: app.name.clone(),
                        app_revision: app.revision,
                        propose: input.propose.unwrap_or(false),
                        synced_revision: 0,
                    });
                    (doc, path, "app")
                }
                (None, None) => (
                    Document {
                        layers: default_layers(),
                        ..Document::default()
                    },
                    None,
                    "new",
                ),
                (Some(raw), None) => {
                    let file = self.shared.allowed.resolve_read(raw, OPEN_EXTS)?;
                    let ext = file
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    if ext == "tlaku" {
                        (project::load(&file)?, Some(file), "tlaku")
                    } else {
                        let imported = crate::project::import_untrusted(&file)?;
                        warnings = imported.warnings;
                        let doc = Document {
                            objects: imported.objects,
                            layers: imported.new_layers,
                            ..Document::default()
                        };
                        (doc, None, "import")
                    }
                }
            };
            // La cama: el argumento gana; si no viene, la que trae el archivo; si no, la de fábrica.
            let saved = doc.layout.clone();
            let bed = match (input.bed_mm, &saved) {
                (Some(_), _) => check_bed(input.bed_mm)?,
                (None, Some(l)) if check_bed(Some(l.bed_mm)).is_ok() => l.bed_mm,
                (None, _) => DEFAULT_BED_MM,
            };
            let mut ws = self
                .shared
                .workspace
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let open = ws.insert(doc, path, bed)?;
            // Las hojas que se guardaron con el archivo vuelven para que `tlaku_check_design`
            // revise cada pieza contra su hoja sin que se le pase `sheet_mm`.
            open.sheets = saved.and_then(|l| l.sheets).and_then(|s| {
                check_bed(Some(s.size_mm)).ok().map(|size_mm| SheetLayout {
                    size_mm,
                    count: s.count.map(|c| c as usize),
                })
            });
            open.linked = linked;
            let revision = open.revision;
            if let Some(l) = open.linked.as_mut() {
                l.synced_revision = revision;
            }
            let out = OpenOutput {
                doc_id: open.id.clone(),
                revision: open.revision,
                source: source.to_string(),
                linked: open.linked.as_ref().map(LinkedInfo::of),
                path: open.path.as_ref().map(|p| p.display().to_string()),
                bed_mm: open.bed_mm,
                object_count: open.doc.objects.len(),
                layers: layer_infos(&open.doc),
                bbox_mm: doc_bbox(&open.doc),
                warnings,
            };
            let summary = format!(
                "Opened {} ({source}) rev {}: {} object(s), bbox {}, bed {} x {} mm.{} Layers: {}.{}{}",
                out.doc_id,
                out.revision,
                out.object_count,
                bbox_text(out.bbox_mm),
                out.bed_mm[0],
                out.bed_mm[1],
                open.sheets.map_or(String::new(), |l| format!(
                    " Saved sheets restored: {} x {} mm each{}.",
                    l.size_mm[0],
                    l.size_mm[1],
                    l.count.map_or(String::new(), |c| format!(", {c} of them"))
                )),
                layers_text(&out.layers),
                out.linked.as_ref().map_or(String::new(), |l| format!(
                    " Live: linked to app tab {} '{}' (app revision {}): {}",
                    l.tab_id,
                    l.tab_name,
                    l.app_revision,
                    if l.proposal_mode {
                        "proposal mode: your edits stay local until you call tlaku_propose_in_app, which asks the user to Apply or Discard."
                    } else {
                        "every batch you apply is also applied there as one undoable step."
                    }
                )),
                if out.warnings.is_empty() {
                    String::new()
                } else {
                    format!(" Warnings: {}", out.warnings.join(" | "))
                }
            );
            reply(summary, &out)
        })())
    }

    #[tool(
        name = "tlaku_doc_info",
        description = "Summary of an open document: revision, bed size, layers with their mode, speed and power, \
object count, overall bounding box in mm and whether it has unsaved changes.",
        input_schema = schema_of::<DocIdInput>(),
        output_schema = schema_of::<DocInfoOutput>(),
        annotations(
            title = "Document summary",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn doc_info(
        &self,
        Parameters(input): Parameters<DocIdInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            let out = DocInfoOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                units: "mm".to_string(),
                path: d.path.as_ref().map(|p| p.display().to_string()),
                bed_mm: d.bed_mm,
                object_count: d.doc.objects.len(),
                layers: layer_infos(&d.doc),
                bbox_mm: doc_bbox(&d.doc),
                unsaved_changes: d.dirty(),
                undo_depth: d.undo_depth(),
                linked: d.linked.as_ref().map(LinkedInfo::of),
            };
            let summary = format!(
                "{} rev {}{}: {} object(s), bbox {}, bed {} x {} mm, {}. Layers: {}.",
                out.doc_id,
                out.revision,
                out.path
                    .as_ref()
                    .map_or(String::new(), |p| format!(" ({p})")),
                out.object_count,
                bbox_text(out.bbox_mm),
                out.bed_mm[0],
                out.bed_mm[1],
                if out.unsaved_changes {
                    "unsaved changes"
                } else {
                    "saved"
                },
                layers_text(&out.layers)
            ) + &out.linked.as_ref().map_or(String::new(), |l| {
                format!(
                    " Live: follows app tab {} '{}' (app revision {}){}.",
                    l.tab_id,
                    l.tab_name,
                    l.app_revision,
                    if l.proposal_mode {
                        ", proposal mode (edits stay local until tlaku_propose_in_app)"
                    } else {
                        ""
                    }
                )
            });
            reply(summary, &out)
        }))
    }

    #[tool(
        name = "tlaku_save_as",
        description = "Save the document as a .tlaku project file inside an allowed folder. Refuses to replace an \
existing file unless overwrite is true. The folder must already exist.",
        input_schema = schema_of::<SaveAsInput>(),
        output_schema = schema_of::<SaveAsOutput>(),
        annotations(
            title = "Save as .tlaku",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn save_as(
        &self,
        Parameters(input): Parameters<SaveAsInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            let target = self.shared.allowed.resolve_write(
                &input.path,
                &["tlaku"],
                input.overwrite.unwrap_or(false),
            )?;
            let bytes = project::save(&target, &d.doc_for_save())?;
            d.path = Some(target.clone());
            d.saved_revision = Some(d.revision);
            let out = SaveAsOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                path: target.display().to_string(),
                bytes,
            };
            reply(
                format!(
                    "Saved {} rev {} to {} ({bytes} bytes).",
                    out.doc_id, out.revision, out.path
                ),
                &out,
            )
        }))
    }

    #[tool(
        name = "tlaku_export",
        description = "Export the document (or some objects) to SVG, DXF, PDF or PNG inside an allowed folder. \
The format comes from the file extension. Refuses to replace an existing file unless overwrite is true. \
This writes a design file; it never sends anything to a machine.",
        input_schema = schema_of::<ExportInput>(),
        output_schema = schema_of::<ExportOutput>(),
        annotations(
            title = "Export SVG/DXF/PDF/PNG",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn export(
        &self,
        Parameters(input): Parameters<ExportInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.with_doc(&input.doc_id, |d| {
            let format = match input.format.or_else(|| ExportFormat::from_path(&input.path)) {
                Some(f) => f,
                None => fail!(
                    "Cannot tell the format from '{}': use a .svg, .dxf, .pdf or .png extension or pass format.",
                    input.path
                ),
            };
            let target = self.shared.allowed.resolve_write(
                &input.path,
                &[format.ext()],
                input.overwrite.unwrap_or(false),
            )?;
            let sel = match &input.ids {
                Some(ids) => Some(selection(&d.doc, ids)?),
                None => None,
            };
            let sel = sel.as_deref();
            // Un SVG, PDF o PNG incrusta los archivos de las imágenes del documento: un `.tlaku`
            // ajeno puede apuntar a cualquier archivo, así que solo se leen los de carpetas
            // permitidas.
            if format != ExportFormat::Dxf {
                for o in &d.doc.objects {
                    if let tlaku_doc::ObjectKind::Image(img) = &o.kind
                        && sel.is_none_or(|s| s.contains(&o.id))
                        && let Err(e) = self.shared.allowed.resolve_read(
                            &img.source_path,
                            &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "tga"],
                        )
                    {
                        fail!(
                            "Image object '{}' cannot be exported: its file is not readable here ({}). \
                             Copy the image into an allowed folder and import it again, or export without that object (ids).",
                            o.id,
                            e.message()
                        );
                    }
                }
            }
            let export = match format {
                ExportFormat::Svg => tlaku_export::export_svg(
                    &d.doc,
                    sel,
                    &SvgOptions {
                        keep_position: input.keep_position.unwrap_or(false),
                        ..SvgOptions::default()
                    },
                ),
                ExportFormat::Dxf => tlaku_export::export_dxf(&d.doc, sel, &DxfOptions::default()),
                ExportFormat::Pdf => tlaku_export::export_pdf(&d.doc, sel, &PdfOptions::default()),
                ExportFormat::Png => {
                    let dpi = input.dpi.unwrap_or(300.0);
                    if !dpi.is_finite() || !(10.0..=1200.0).contains(&dpi) {
                        fail!("dpi must be between 10 and 1200 (got {dpi}).");
                    }
                    tlaku_export::export_png(
                        &d.doc,
                        sel,
                        &PngOptions {
                            dpi,
                            ..PngOptions::default()
                        },
                    )
                }
            }
            .map_err(|e| ToolError::new(format!("{e} Add shapes with tlaku_apply_ops first, or pick other ids.")))?;
            project::write_atomic(&target, &export.bytes)?;
            let out = ExportOutput {
                doc_id: d.id.clone(),
                revision: d.revision,
                path: target.display().to_string(),
                format,
                bytes: export.bytes.len(),
                size_mm: [
                    crate::describe::r3(export.size_mm[0]),
                    crate::describe::r3(export.size_mm[1]),
                ],
                warnings: export.warnings,
            };
            reply(
                format!(
                    "Exported {} rev {} as {} to {} ({} bytes, {} x {} mm).{}",
                    out.doc_id,
                    out.revision,
                    out.format.ext(),
                    out.path,
                    out.bytes,
                    out.size_mm[0],
                    out.size_mm[1],
                    if out.warnings.is_empty() {
                        String::new()
                    } else {
                        format!(" Warnings: {}", out.warnings.join(" | "))
                    }
                ),
                &out,
            )
        }))
    }

    #[tool(
        name = "tlaku_undo",
        description = "Undo the last batch of changes made through tlaku_apply_ops, tlaku_generate_part or \
tlaku_set_layer on this document. Call it repeatedly to go further back (up to 50 batches). The revision still \
goes up. On a live document (linked to an app tab) the previous state is sent to the app as a new undoable step \
(in proposal mode it stays local); \
if the user changed the design in the meantime it reports a conflict instead of overwriting.",
        input_schema = schema_of::<DocIdInput>(),
        output_schema = schema_of::<UndoOutput>(),
        annotations(
            title = "Undo last batch",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn undo(
        &self,
        Parameters(input): Parameters<DocIdInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish(self.edit_doc(&input.doc_id, |d| {
            let Some((label, revision)) = d.undo() else {
                fail!("Nothing to undo in {}: no batch has been applied (or all were already undone).", d.id);
            };
            let out = UndoOutput {
                doc_id: d.id.clone(),
                revision,
                undone: label,
                undo_depth: d.undo_depth(),
            };
            reply(
                format!(
                    "Undid '{}' on {}: now revision {}, {} more batch(es) can be undone.",
                    out.undone, out.doc_id, out.revision, out.undo_depth
                ),
                &out,
            )
        }).await)
    }
}
