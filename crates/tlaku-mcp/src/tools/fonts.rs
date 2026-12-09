//! `tlaku_list_fonts`: las familias que acepta `add_text`.

use super::{finish, reply};
use crate::fail;
use crate::schema::schema_of;
use crate::server::TlakuServer;
use rmcp::ErrorData;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tlaku_text::FontLibrary;

const DEFAULT_LIMIT: usize = 60;
const MAX_LIMIT: usize = 500;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListFontsInput {
    /// Only families whose name contains this text (case-insensitive).
    pub query: Option<String>,
    /// How many to return (default 60, maximum 500).
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FontEntry {
    pub family: String,
    /// `single_line` fonts (Hershey) draw open strokes: good for engraving or scoring, not for
    /// cutting letters out. `outline` fonts give closed letter shapes.
    pub kind: String,
    /// Available styles, e.g. Regular, Bold, Italic.
    pub styles: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListFontsOutput {
    /// Families matching the query (all pages).
    pub total: usize,
    pub fonts: Vec<FontEntry>,
}

#[tool_router(router = fonts_router, vis = "pub(crate)")]
impl TlakuServer {
    #[tool(
        name = "tlaku_list_fonts",
        description = "List the font families usable in the add_text operation: the built-in single-line Hershey \
fonts (always available) and the outline fonts installed on this computer. Filter with query.",
        input_schema = schema_of::<ListFontsInput>(),
        output_schema = schema_of::<ListFontsOutput>(),
        annotations(
            title = "List fonts",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_fonts(
        &self,
        Parameters(input): Parameters<ListFontsInput>,
    ) -> Result<CallToolResult, ErrorData> {
        finish((|| {
            let limit = input.limit.unwrap_or(DEFAULT_LIMIT);
            if limit == 0 || limit > MAX_LIMIT {
                fail!("limit must be between 1 and {MAX_LIMIT} (got {limit}).");
            }
            let lib = FontLibrary::system_shared();
            let mut all = lib.line_families();
            all.extend(lib.families());
            let q = input.query.as_deref().map(str::to_lowercase);
            let matching: Vec<FontEntry> = all
                .into_iter()
                .filter(|f| {
                    q.as_ref()
                        .is_none_or(|q| f.family.to_lowercase().contains(q))
                })
                .map(|f| FontEntry {
                    family: f.family,
                    kind: if f.single_line {
                        "single_line"
                    } else {
                        "outline"
                    }
                    .to_string(),
                    styles: f.styles,
                })
                .collect();
            let total = matching.len();
            let fonts: Vec<FontEntry> = matching.into_iter().take(limit).collect();
            let mut text = format!("{total} font(s) match; showing {}.", fonts.len());
            for f in &fonts {
                text.push_str(&format!(
                    "\n- {} [{}] {}",
                    f.family,
                    f.kind,
                    f.styles.join("/")
                ));
            }
            if fonts.len() < total {
                text.push_str("\nUse query to narrow the list.");
            }
            reply(text, &ListFontsOutput { total, fonts })
        })())
    }
}
