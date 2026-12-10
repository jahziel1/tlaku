//! Esquemas JSON de las herramientas, generados desde los tipos de Rust con `schemars`.
//!
//! Se inlinean los subesquemas (sin `$ref`/`$defs`) y se simplifican los opcionales: los clientes
//! MCP (y los modelos que leen el esquema) manejan mejor `{"type": "string"}` que
//! `{"type": ["string", "null"]}`, y un campo opcional ya se expresa dejándolo fuera de `required`
//! (serde sigue aceptando `null`). También se quitan los `format` numéricos de Rust (`double`,
//! `uint64`...), que no son estándar. El esquema raíz no lleva `$schema` ni `title`, y el
//! generador es determinista, así que la captura de `tools/list` de las pruebas es estable.

use rmcp::model::JsonObject;
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::Value;
use std::sync::Arc;

pub fn schema_of<T: JsonSchema>() -> Arc<JsonObject> {
    let mut settings = SchemaSettings::draft2020_12();
    settings.inline_subschemas = true;
    let schema = settings.into_generator().into_root_schema_for::<T>();
    let mut value = serde_json::to_value(schema).expect("un esquema siempre se serializa");
    if let Some(obj) = value.as_object_mut() {
        obj.remove("$schema");
        obj.remove("title");
    }
    simplify(&mut value);
    match value {
        Value::Object(map) => Arc::new(map),
        _ => unreachable!("el esquema raíz de una herramienta es un objeto"),
    }
}

fn is_null_schema(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("null")
        && v.as_object().is_some_and(|o| o.len() == 1)
}

/// Quita lo anulable y los `format` de números, en todo el árbol.
fn simplify(v: &mut Value) {
    match v {
        Value::Array(items) => items.iter_mut().for_each(simplify),
        Value::Object(map) => {
            // Los valores del esquema van dentro de `properties` (cada clave es un nombre de campo,
            // no una palabra clave), así que se recorre todo igual.
            for child in map.values_mut() {
                simplify(child);
            }
            // "type": ["string", "null"] -> "type": "string"
            if let Some(Value::Array(types)) = map.get_mut("type") {
                types.retain(|t| t.as_str() != Some("null"));
                if types.len() == 1 {
                    let only = types.remove(0);
                    map.insert("type".into(), only);
                }
            }
            // "enum": [..., null] -> sin null
            if let Some(Value::Array(values)) = map.get_mut("enum") {
                values.retain(|x| !x.is_null());
            }
            // anyOf/oneOf con un miembro nulo: se quita; si queda uno, sube al nivel del padre.
            for key in ["anyOf", "oneOf"] {
                let Some(Value::Array(members)) = map.get_mut(key) else {
                    continue;
                };
                members.retain(|m| !is_null_schema(m));
                if members.len() == 1 {
                    let only = members.remove(0);
                    map.remove(key);
                    if let Value::Object(inner) = only {
                        for (k, val) in inner {
                            // La descripción del padre (la del campo) manda sobre la del tipo.
                            map.entry(k).or_insert(val);
                        }
                    }
                }
            }
            if let Some(Value::String(f)) = map.get("format")
                && (f == "double" || f == "float" || f.starts_with("uint") || f.starts_with("int"))
            {
                map.remove("format");
            }
        }
        _ => {}
    }
}
