//! Aplicar el lote de operaciones del script sobre una **copia** del documento.
//!
//! El script no toca el diseño: solo registra operaciones. Aquí se aplican con el mismo `Batch` que
//! `tlaku_apply_ops` (todo o nada); si una falla, el diseño original no cambia y el error lleva la
//! línea de la llamada a `tlaku.ops.*` que generó esa operación.

use crate::engine::{EngineInput, RegisteredOp, ScriptEngine, ScriptMeta};
use crate::error::{ErrorKind, ScriptError};
use crate::limits::Limits;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::time::{Duration, Instant};
use tlaku_doc::Document;
use tlaku_mcp::design_ops::{AllowedDirs, Batch, Effects};

/// Cuántos objetos crea, cambia y borra el lote (netos: un objeto creado y borrado no cuenta).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub created: usize,
    pub changed: usize,
    pub deleted: usize,
    /// Operaciones que registró el script.
    pub ops: usize,
}

/// El resultado de una corrida: el documento propuesto (para la vista previa) y lo que hizo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptRun {
    pub meta: ScriptMeta,
    /// El diseño ya con el lote aplicado (el original no se toca).
    pub document: Document,
    pub summary: Summary,
    /// Avisos de las operaciones (`ops[i]: ...`).
    pub notes: Vec<String>,
    /// Lo que tardó el motor más lo que tardó aplicar el lote.
    pub elapsed: Duration,
}

/// Corre un script contra `doc` con los valores por omisión de sus parámetros. No modifica `doc`.
pub fn run_script(
    engine: &dyn ScriptEngine,
    source: &str,
    doc: &Document,
    selection: &[String],
    limits: &Limits,
) -> Result<ScriptRun, ScriptError> {
    run_script_with(engine, source, doc, selection, &Map::new(), limits)
}

/// Como [`run_script`], con los valores del formulario de `params` (el motor los valida y acota).
pub fn run_script_with(
    engine: &dyn ScriptEngine,
    source: &str,
    doc: &Document,
    selection: &[String],
    values: &Map<String, Value>,
    limits: &Limits,
) -> Result<ScriptRun, ScriptError> {
    run_script_full(engine, source, doc, selection, values, None, limits)
}

/// Como [`run_script_with`], más el tamaño de la cama (`[ancho, alto]` en mm) del perfil de máquina activo,
/// que el script lee como `tlaku.doc.bed_mm`. Un valor que no es un ancho y un alto razonables (no finito,
/// cero, negativo, enorme) se ignora y el script ve `null`; con `None`, también.
pub fn run_script_full(
    engine: &dyn ScriptEngine,
    source: &str,
    doc: &Document,
    selection: &[String],
    values: &Map<String, Value>,
    bed_mm: Option<[f64; 2]>,
    limits: &Limits,
) -> Result<ScriptRun, ScriptError> {
    let started = Instant::now();
    let input = EngineInput::from_document(doc, selection)
        .with_bed(bed_mm)
        .with_values(values.clone());
    let out = engine.run(source, &input, limits)?;
    let (document, summary, notes) = apply_ops(doc, &out.ops, limits)?;
    Ok(ScriptRun {
        meta: out.meta,
        document,
        summary,
        notes,
        elapsed: started.elapsed(),
    })
}

fn apply_ops(
    doc: &Document,
    ops: &[RegisteredOp],
    limits: &Limits,
) -> Result<(Document, Summary, Vec<String>), ScriptError> {
    if ops.is_empty() {
        return Ok((doc.clone(), Summary::default(), Vec::new()));
    }
    let allowed = AllowedDirs::default();
    let mut batch = Batch::new(doc.clone(), &allowed);
    let list: Vec<_> = ops.iter().map(|r| r.op.clone()).collect();
    let started = Instant::now();
    let limit_ms = u64::try_from(limits.batch_time.as_millis()).unwrap_or(u64::MAX);
    let run = batch
        .run_steps(&list, |_| {
            if started.elapsed() > limits.batch_time {
                Err("The batch took too long to apply.".to_string())
            } else {
                Ok(())
            }
        })
        .map_err(|f| {
            let reg = ops.get(f.index);
            let kind = if f.message == "The batch took too long to apply." {
                ErrorKind::BatchTimeout { limit_ms }
            } else {
                ErrorKind::Batch
            };
            ScriptError::new(kind, format!("ops[{}] ({}): {}", f.index, f.op, f.message))
                .at(reg.and_then(|r| r.line), reg.and_then(|r| r.column))
        })?;
    let new_doc = batch.doc;

    let (mut created, mut changed, mut deleted, mut notes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, (_, fx)) in run.into_iter().enumerate() {
        let Effects {
            created: c,
            changed: ch,
            deleted: d,
            notes: n,
        } = fx;
        created.extend(c);
        changed.extend(ch);
        deleted.extend(d);
        notes.extend(n.into_iter().map(|n| format!("ops[{i}]: {n}")));
    }
    dedupe(&mut created);
    dedupe(&mut changed);
    dedupe(&mut deleted);
    created.retain(|id| new_doc.object(id).is_some());
    changed.retain(|id| !created.contains(id) && new_doc.object(id).is_some());
    deleted.retain(|id| new_doc.object(id).is_none() && doc.object(id).is_some());
    let summary = Summary {
        created: created.len(),
        changed: changed.len(),
        deleted: deleted.len(),
        ops: ops.len(),
    };
    Ok((new_doc, summary, notes))
}

fn dedupe(v: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|s| seen.insert(s.clone()));
}
