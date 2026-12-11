//! El contrato del motor de JavaScript. Hoy lo implementa QuickJS (`quickjs.rs`); si en algún
//! objetivo no compilara, se cambia a Boa implementando este mismo trait, sin tocar la API ni la
//! interfaz (sección 2 del diseño).

use crate::error::ScriptError;
use crate::limits::Limits;
use serde::Serialize;
use serde_json::json;
use std::collections::HashSet;
use std::time::Duration;
use tlaku_doc::Document;
use tlaku_mcp::design_ops::{MAX_OBJECTS, Op, doc_bbox, layer_infos, object_info};

/// Lo que un script declara con `tlaku.script({...})`.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct ScriptMeta {
    pub api: u64,
    pub name: String,
    pub description: String,
}

/// Lo que el script ve del diseño: **solo lectura** y sin rutas del disco (`tlaku.doc`).
#[derive(Debug, Clone)]
pub struct EngineInput {
    /// `tlaku.doc` como JSON: `layers`, `objects`, `selection`, `bounds_mm`.
    pub doc_json: String,
    /// Ids de los objetos del diseño (para no repetirlos al inventar ids).
    pub object_ids: HashSet<String>,
    /// Ids de grupos del diseño (un id de grupo no es un objeto simple).
    pub group_ids: HashSet<String>,
}

impl EngineInput {
    /// Arma lo que ve el script con las mismas descripciones que el MCP (`describe`): cajas en mm,
    /// nodos, capas. No incluye puntos ni rutas.
    pub fn from_document(doc: &Document, selection: &[String]) -> Self {
        let objects: Vec<_> = doc
            .objects
            .iter()
            .take(MAX_OBJECTS)
            .map(|o| object_info(doc, o))
            .collect();
        let value = json!({
            "layers": layer_infos(doc),
            "objects": objects,
            "selection": selection,
            "bounds_mm": doc_bbox(doc),
        });
        Self {
            doc_json: value.to_string(),
            object_ids: doc.objects.iter().map(|o| o.id.clone()).collect(),
            group_ids: doc.objects.iter().filter_map(|o| o.group.clone()).collect(),
        }
    }
}

/// Una operación que el script registró, ya validada por `parse_op`.
#[derive(Debug, Clone)]
pub struct RegisteredOp {
    pub op: Op,
    /// Línea (y columna) de la llamada a `tlaku.ops.*` que la generó.
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// Lo que devuelve una corrida del motor.
#[derive(Debug, Clone)]
pub struct EngineOutput {
    pub meta: ScriptMeta,
    pub ops: Vec<RegisteredOp>,
    /// Cuánto tardó el motor (sin aplicar el lote).
    pub elapsed: Duration,
}

/// Un motor de JavaScript aislado.
pub trait ScriptEngine {
    /// Evalúa el archivo sin llamar a `run` y devuelve lo que declara. Tope de tiempo de
    /// `limits.inspect_time`.
    fn inspect(&self, source: &str, limits: &Limits) -> Result<ScriptMeta, ScriptError>;

    /// Evalúa el archivo y llama a `run`; devuelve las operaciones que el script registró. No toca el
    /// diseño: aplicar el lote es cosa de [`crate::run_script`].
    fn run(
        &self,
        source: &str,
        input: &EngineInput,
        limits: &Limits,
    ) -> Result<EngineOutput, ScriptError>;
}
