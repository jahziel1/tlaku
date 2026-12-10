//! MCP Apps (extensión `io.modelcontextprotocol/ui`, especificación 2026-01-26): decidir una
//! propuesta dentro del chat.
//!
//! Solo para los clientes que declaran la extensión en `initialize`
//! (`capabilities.extensions["io.modelcontextprotocol/ui"].mimeTypes` con `text/html;profile=mcp-app`):
//!
//! - `tlaku_propose_in_app` lleva `_meta.ui.resourceUri` apuntando a [`PROPOSAL_URI`];
//! - se publica `tlaku_decide_proposal`, con `_meta.ui.visibility = ["app"]` (solo la vista la
//!   llama; el host no se la ofrece al modelo);
//! - `resources/list` y `resources/read` sirven la vista (`assets/proposal.html`).
//!
//! Para cualquier otro cliente nada de esto existe: `tools/list` es el de siempre y la
//! herramienta de decidir responde como una desconocida.

use rmcp::ErrorData;
use rmcp::model::{ClientCapabilities, MetaObject, Resource, ResourceContents, Tool};
use serde_json::{Value, json};

/// Nombre de la extensión en `capabilities.extensions`.
pub(crate) const EXTENSION_ID: &str = "io.modelcontextprotocol/ui";
/// Tipo del recurso HTML de una vista (el que el cliente declara en `mimeTypes`).
pub(crate) const APP_MIME: &str = "text/html;profile=mcp-app";
/// Dirección de la vista de la propuesta.
pub(crate) const PROPOSAL_URI: &str = "ui://tlaku/proposal";
/// La herramienta que solo llama la vista.
pub(crate) const DECIDE_TOOL: &str = "tlaku_decide_proposal";
/// La herramienta que abre la vista.
pub(crate) const PROPOSE_TOOL: &str = "tlaku_propose_in_app";

/// El HTML de la vista: un solo archivo, sin nada externo.
const PROPOSAL_HTML: &str = include_str!("../assets/proposal.html");

/// Lo que se suma a la descripción de `tlaku_propose_in_app` para estos clientes.
const PROPOSE_NOTE: &str = " In clients with MCP Apps the user also sees the proposal in the chat and can decide there; this call returns the same decision wherever they use.";

/// ¿Declaró el cliente la extensión de MCP Apps con HTML?
pub(crate) fn client_supports_ui(caps: Option<&ClientCapabilities>) -> bool {
    let Some(ext) = caps
        .and_then(|c| c.extensions.as_ref())
        .and_then(|e| e.get(EXTENSION_ID))
    else {
        return false;
    };
    ext.get("mimeTypes")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|m| m.as_str() == Some(APP_MIME)))
}

fn meta_of(value: Value) -> MetaObject {
    match value {
        Value::Object(o) => MetaObject(o),
        _ => MetaObject::new(),
    }
}

/// La lista de herramientas que ve un cliente: sin la extensión, la lista tal cual menos las
/// herramientas solo de la app; con ella, además `_meta.ui` en las que lo llevan.
pub(crate) fn tools_for_client(mut tools: Vec<Tool>, ui: bool) -> Vec<Tool> {
    if !ui {
        tools.retain(|t| t.name != DECIDE_TOOL);
        return tools;
    }
    for t in &mut tools {
        if t.name == DECIDE_TOOL {
            t.meta = Some(meta_of(json!({"ui": {"visibility": ["app"]}})));
        } else if t.name == PROPOSE_TOOL {
            t.meta = Some(meta_of(json!({"ui": {"resourceUri": PROPOSAL_URI}})));
            if let Some(d) = &t.description {
                t.description = Some(format!("{d}{PROPOSE_NOTE}").into());
            }
        }
    }
    tools
}

/// Los recursos que se listan: la vista, solo para clientes con la extensión.
pub(crate) fn resources_for_client(ui: bool) -> Vec<Resource> {
    if !ui {
        return Vec::new();
    }
    vec![
        Resource::new(PROPOSAL_URI, "proposal")
            .with_title("Tlaku proposal")
            .with_description(
                "Shows the design an agent proposes, with Apply and Discard buttons for the user.",
            )
            .with_mime_type(APP_MIME),
    ]
}

/// `resources/read`: el HTML de la vista (con su `_meta.ui` sin dominios externos: la política
/// por omisión de la especificación no deja salir nada de la vista).
pub(crate) fn read_resource(uri: &str, ui: bool) -> Result<Vec<ResourceContents>, ErrorData> {
    if !ui || uri != PROPOSAL_URI {
        return Err(ErrorData::resource_not_found(
            format!("resource not found: {uri}"),
            None,
        ));
    }
    Ok(vec![ResourceContents::TextResourceContents {
        uri: PROPOSAL_URI.to_string(),
        mime_type: Some(APP_MIME.to_string()),
        text: PROPOSAL_HTML.to_string(),
        meta: Some(meta_of(json!({"ui": {"prefersBorder": true}}))),
    }])
}
