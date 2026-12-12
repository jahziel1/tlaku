//! El contrato del motor de JavaScript. Hoy lo implementa QuickJS (`quickjs.rs`); si en algún
//! objetivo no compilara, se cambia a Boa implementando este mismo trait, sin tocar la API ni la
//! interfaz (sección 2 del diseño).

use crate::error::ScriptError;
use crate::limits::Limits;
use crate::params::ParamDecl;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tlaku_doc::Document;
use tlaku_mcp::design_ops::{MAX_OBJECTS, Op, doc_bbox, layer_infos, object_info};

/// Lo que un script declara con `tlaku.script({...})`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptMeta {
    pub api: u64,
    pub name: String,
    pub description: String,
    /// Nombre y descripción en inglés (opcionales; la interfaz usa los que correspondan a su idioma).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description_en: Option<String>,
    /// El formulario: los parámetros en el orden en que el script los declaró.
    pub params: Vec<ParamDecl>,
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
    /// Valores de `params` que mandó la interfaz (sin validar: el motor los valida y acota contra lo
    /// que el script declaró). Vacío = todos los `default`.
    pub values: Map<String, Value>,
    /// El documento, para lo que se calcula en Rust bajo demanda (`tlaku.doc.outline`). `None` al
    /// inspeccionar: sin diseño no hay contornos.
    pub document: Option<Arc<Document>>,
    /// Tamaño de la cama de la máquina activa (`tlaku.doc.bed_mm`), en mm: solo ancho y alto.
    pub bed_mm: Option<[f64; 2]>,
}

/// Cama aceptada por el motor: dos números finitos entre 1 mm y 100 m (lo demás se ignora).
pub fn sane_bed(bed: [f64; 2]) -> Option<[f64; 2]> {
    let ok = |v: f64| v.is_finite() && (1.0..=100_000.0).contains(&v);
    (ok(bed[0]) && ok(bed[1])).then_some(bed)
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
            values: Map::new(),
            document: Some(Arc::new(doc.clone())),
            bed_mm: None,
        }
    }

    /// El tamaño de la cama del perfil de máquina activo (`tlaku.doc.bed_mm`); un valor que no es un
    /// ancho y un alto razonables se ignora (el script ve `null`).
    pub fn with_bed(mut self, bed_mm: Option<[f64; 2]>) -> Self {
        self.bed_mm = bed_mm.and_then(sane_bed);
        self
    }

    /// Los valores del formulario (`params`) con los que se llamará a `run`.
    pub fn with_values(mut self, values: Map<String, Value>) -> Self {
        self.values = values;
        self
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
