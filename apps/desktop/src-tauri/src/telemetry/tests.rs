//! Pruebas del esquema y de los eventos. Agregación, identificadores, cola y datos del equipo:
//! `tests_state.rs`; envío contra un servidor local: `tests_net.rs`. **Nada toca la carpeta real de la app**:
//! todo va a carpetas temporales.

use super::Telemetry;
use super::schema::*;
use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("tlaku-telemetry-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn is_empty(&self) -> bool {
        fs::read_dir(&self.0).unwrap().next().is_none()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------------------------
// Validador mínimo del esquema (`telemetry/schema/v1.json`), independiente del código de producción
// ---------------------------------------------------------------------------------------------

pub(super) fn schema_json() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../telemetry/schema/v1.json"
    );
    serde_json::from_str(&fs::read_to_string(path).expect("telemetry/schema/v1.json")).unwrap()
}

fn check_type(schema: &Value, name: &str, v: &Value, at: &str) -> Result<(), String> {
    let ty = &schema["types"][name];
    let bad = |why: &str| Err(format!("{at}: {why}"));
    if let Some(list) = ty.get("enum") {
        let ok = v
            .as_str()
            .is_some_and(|s| list.as_array().unwrap().iter().any(|e| e == s));
        return if ok { Ok(()) } else { bad("fuera de la lista") };
    }
    if let Some(p) = ty.get("pattern") {
        let re = Regex::new(p.as_str().unwrap()).unwrap();
        return if v.as_str().is_some_and(|s| re.is_match(s)) {
            Ok(())
        } else {
            bad("no cumple el patrón")
        };
    }
    if let Some(range) = ty.get("int") {
        let (min, max) = (
            range["min"].as_i64().unwrap(),
            range["max"].as_i64().unwrap(),
        );
        return match v.as_i64() {
            Some(n) if (min..=max).contains(&n) => Ok(()),
            _ => bad("entero fuera de rango"),
        };
    }
    if ty.get("bool").is_some() {
        return if v.is_boolean() {
            Ok(())
        } else {
            bad("no es booleano")
        };
    }
    bad("tipo desconocido en el esquema")
}

fn check_fields(
    schema: &Value,
    obj: &serde_json::Map<String, Value>,
    spec: &Value,
    at: &str,
    skip: &[&str],
) -> Result<(), String> {
    let empty = serde_json::Map::new();
    let required = spec["required"].as_object().unwrap_or(&empty);
    let optional = spec["optional"].as_object().unwrap_or(&empty);
    for (key, ty) in required {
        let v = obj.get(key).ok_or_else(|| format!("{at}.{key}: falta"))?;
        check_type(schema, ty.as_str().unwrap(), v, &format!("{at}.{key}"))?;
    }
    for (key, v) in obj {
        if let Some(ty) = optional.get(key) {
            check_type(schema, ty.as_str().unwrap(), v, &format!("{at}.{key}"))?;
        } else if !required.contains_key(key) && !skip.contains(&key.as_str()) {
            return Err(format!("{at}.{key}: campo no permitido"));
        }
    }
    Ok(())
}

/// Aplica el esquema v1 a un lote ya serializado.
pub(super) fn validate_batch(schema: &Value, batch: &Value) -> Result<(), String> {
    let obj = batch.as_object().ok_or("el lote no es un objeto")?;
    let size = serde_json::to_string(batch).unwrap().len() as u64;
    if size > schema["limits"]["max_bytes"].as_u64().unwrap() {
        return Err("lote demasiado grande".into());
    }
    check_fields(schema, obj, &schema["batch"], "batch", &["app", "events"])?;
    let app = obj
        .get("app")
        .and_then(Value::as_object)
        .ok_or("falta app")?;
    check_fields(schema, app, &schema["app"], "app", &[])?;
    let events = obj
        .get("events")
        .and_then(Value::as_array)
        .ok_or("falta events")?;
    if events.is_empty() || events.len() as u64 > schema["limits"]["max_events"].as_u64().unwrap() {
        return Err("número de eventos fuera de rango".into());
    }
    for (i, ev) in events.iter().enumerate() {
        let ev = ev.as_object().ok_or("evento no es un objeto")?;
        let t = ev.get("t").and_then(Value::as_str).ok_or("evento sin t")?;
        let spec = schema["events"]
            .get(t)
            .ok_or_else(|| format!("evento {i}: tipo `{t}` desconocido"))?;
        check_fields(schema, ev, spec, &format!("events[{i}]"), &["t"])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Muestras
// ---------------------------------------------------------------------------------------------

fn sample_events() -> Vec<Event> {
    vec![
        Event::SessionStart,
        Event::Feature {
            id: "shapes.rect".into(),
            n: 4,
        },
        Event::Machine {
            kind: "grbl".into(),
            fw: normalize_firmware("Grbl 1.1h"),
            bed: bed_label(410.0, 395.0),
            ok: true,
            err: None,
        },
        Event::Machine {
            kind: "ruida".into(),
            fw: String::new(),
            bed: String::new(),
            ok: false,
            err: Some("ruida_no_ack".into()),
        },
        Event::Job {
            kind: "grbl".into(),
            mode: "mixed".into(),
            result: "finished".into(),
            min: minutes_bucket(7.0).into(),
            layers: layers_bucket(3).into(),
        },
        Event::Error {
            code: "gcode_zero_power".into(),
            place: "machine.start".into(),
        },
        Event::Crash {
            src: "rust".into(),
            at: "tlaku_raster::scan:196".into(),
        },
        Event::Crash {
            src: "ui".into(),
            at: "Panel.tsx:12".into(),
        },
    ]
}

pub(super) fn full_telemetry() -> Telemetry {
    let t = Telemetry::new();
    t.set_context("en", "simple");
    for e in sample_events() {
        t.record(e);
    }
    t
}

// ---------------------------------------------------------------------------------------------
// Esquema
// ---------------------------------------------------------------------------------------------

#[test]
fn todo_lote_armado_cumple_el_esquema() {
    let schema = schema_json();
    let t = full_telemetry();
    let batches = t.take_batches();
    assert_eq!(batches.len(), 1);
    let value: Value = serde_json::from_str(&batches[0]).unwrap();
    validate_batch(&schema, &value).unwrap();
    // La vista previa es el mismo lote (y también cumple).
    let preview = serde_json::to_value(full_telemetry().preview().batch).unwrap();
    validate_batch(&schema, &preview).unwrap();
    assert_eq!(preview["app"]["locale"], "en");
    assert_eq!(preview["app"]["ui"], "simple");
    assert_eq!(preview["events"][0], json!({"t": "session_start"}));
    // `where` es la clave del JSON aunque el campo de Rust se llame `place`.
    assert!(
        preview["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["where"] == "machine.start")
    );
}

#[test]
fn el_validador_de_la_prueba_rechaza_campos_extra_y_valores_malos() {
    let schema = schema_json();
    let good = serde_json::to_value(full_telemetry().preview().batch).unwrap();
    validate_batch(&schema, &good).unwrap();
    let mutate = |f: &dyn Fn(&mut Value)| {
        let mut v = good.clone();
        f(&mut v);
        validate_batch(&schema, &v)
    };
    assert!(
        mutate(&|v| v["extra"] = json!(1)).is_err(),
        "campo extra en el lote"
    );
    assert!(
        mutate(&|v| v["app"]["hostname"] = json!("pc")).is_err(),
        "campo extra en app"
    );
    assert!(
        mutate(&|v| v["events"][1]["note"] = json!("hola")).is_err(),
        "campo extra en un evento"
    );
    assert!(
        mutate(&|v| v["events"][1]["id"] = json!("C:/Users/yo")).is_err(),
        "ruta en un id"
    );
    assert!(
        mutate(&|v| v["events"][0] = json!({"t": "keylog"})).is_err(),
        "evento desconocido"
    );
    assert!(
        mutate(&|v| v["app"]["os"] = json!("beos")).is_err(),
        "enumeración"
    );
    assert!(mutate(&|v| v["events"] = json!([])).is_err(), "sin eventos");
    assert!(mutate(&|v| v["sid"] = json!("ABC")).is_err(), "patrón");
}

#[test]
fn los_validadores_de_rust_coinciden_con_los_patrones_del_esquema() {
    let schema = schema_json();
    let pattern =
        |name: &str| Regex::new(schema["types"][name]["pattern"].as_str().unwrap()).unwrap();
    let samples = [
        "",
        "a",
        "0.1.5",
        "0.1.5-beta.1",
        "12345.1.1",
        "1.2",
        "1.2.3-",
        "1.2.3-UPPER",
        "15",
        "1234",
        "shapes.rect",
        "a.b.c.d",
        "a.b.c.d.e",
        "Shapes",
        "a..b",
        ".a",
        "a.",
        "x_y.z9",
        "gcode_zero_power",
        "machine.start",
        "grbl 1.1h",
        "grbl/1",
        "C:",
        "a:b",
        "400x400",
        "x400",
        "400x",
        "123456x1",
        "ab",
        "tlaku_raster::scan:196",
        "Panel.tsx:12",
        "a:1",
        "a::b:1",
        "a::b",
        "a:::1",
        "a/b:1",
        "a\\b:1",
        ":12",
        "a:1234567",
        "a::b::c::d::e::f::g::h:1",
        "a::b::c::d::e::f::g:1",
        "a:b:1",
        "0123456789abcdef0123456789abcdef",
        "0123456789ABCDEF0123456789abcdef",
        "0123",
        &"x".repeat(70),
        &"a".repeat(41),
        &"a".repeat(48),
        &"a".repeat(49),
        &"a".repeat(32),
        &"a".repeat(33),
    ];
    type Check = fn(&str) -> bool;
    let table: [(&str, Check); 9] = [
        ("hex32", is_hex32),
        ("version", is_version),
        ("os_major", is_os_major),
        ("feature_id", is_dotted_id),
        ("where", is_dotted_id),
        ("code", is_code),
        ("firmware", is_firmware),
        ("bed", is_bed),
        ("crash_at", is_crash_at),
    ];
    for (name, ours) in table {
        let re = pattern(name);
        for s in samples {
            assert_eq!(ours(s), re.is_match(s), "tipo `{name}`, muestra `{s}`");
        }
    }
}

#[test]
fn las_enumeraciones_de_rust_son_las_del_esquema() {
    let schema = schema_json();
    let list = |name: &str| -> Vec<String> {
        schema["types"][name]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    let pairs: [(&str, &[&str]); 11] = [
        ("os", OS),
        ("arch", ARCH),
        ("locale", LOCALE),
        ("install", INSTALL),
        ("ui", UI),
        ("device_kind", DEVICE_KIND),
        ("job_mode", JOB_MODE),
        ("job_result", JOB_RESULT),
        ("job_minutes", JOB_MINUTES),
        ("job_layers", JOB_LAYERS),
        ("crash_src", CRASH_SRC),
    ];
    for (name, ours) in pairs {
        assert_eq!(list(name), ours, "enumeración `{name}`");
    }
    assert_eq!(schema["limits"]["max_events"], MAX_EVENTS);
    assert!(MAX_BATCH_BYTES < schema["limits"]["max_bytes"].as_u64().unwrap() as usize);
}

#[test]
fn ningun_lote_lleva_rutas_ni_dos_puntos_fuera_de_crash_at() {
    let t = full_telemetry();
    let batch = serde_json::to_value(t.preview().batch).unwrap();
    fn walk(v: &Value, key: &str, in_crash_at: bool, out: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                let risky =
                    s.contains('/') || s.contains('\\') || (s.contains(':') && !in_crash_at);
                if risky {
                    out.push(format!("{key} = {s}"));
                }
                if in_crash_at && (s.contains('/') || s.contains('\\')) {
                    out.push(format!("{key} = {s}"));
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, key, false, out)),
            Value::Object(o) => {
                let is_crash = o.get("t").and_then(Value::as_str) == Some("crash");
                for (k, x) in o {
                    walk(x, k, is_crash && k == "at", out);
                }
            }
            _ => {}
        }
    }
    let mut bad = Vec::new();
    walk(&batch, "", false, &mut bad);
    assert!(bad.is_empty(), "campos con `/`, `\\` o `:`: {bad:?}");
}

#[test]
fn un_evento_con_ruta_o_texto_libre_no_entra() {
    let t = Telemetry::new();
    t.record(Event::Feature {
        id: "C:/Users/yo/diseno.tlaku".into(),
        n: 1,
    });
    t.record(Event::Error {
        code: "No se pudo abrir /home/yo/x".into(),
        place: "machine.start".into(),
    });
    t.record(Event::Crash {
        src: "rust".into(),
        at: "/home/yo/src/lib.rs:12".into(),
    });
    t.record(Event::Machine {
        kind: "grbl".into(),
        fw: "Grbl 1.1h".into(),
        bed: String::new(),
        ok: true,
        err: None,
    });
    t.record(Event::Job {
        kind: "grbl".into(),
        mode: "cut".into(),
        result: "finished".into(),
        min: "7".into(),
        layers: "1".into(),
    });
    assert!(t.take_batches().is_empty());
}

#[test]
fn eventos_de_la_interfaz_se_validan() {
    let ok = |v: Value| parse_ui_event(&v).is_ok();
    assert!(ok(json!({"t": "feature", "id": "shapes.rect", "n": 2})));
    assert!(ok(
        json!({"t": "error", "code": "gcode_zero_power", "where": "machine.start"})
    ));
    assert!(ok(json!({"t": "crash", "src": "ui", "at": "Panel.tsx:12"})));
    assert!(ok(
        json!({"t": "machine", "kind": "grbl", "fw": "grbl 1.1h", "bed": "400x400", "ok": true})
    ));
    assert!(
        !ok(json!({"t": "session_start"})),
        "session_start es solo de Rust"
    );
    assert!(!ok(
        json!({"t": "feature", "id": "shapes.rect", "n": 2, "extra": true})
    ));
    assert!(!ok(json!({"t": "session_start", "extra": true})));
    assert!(!ok(json!({"t": "feature", "id": "a/b", "n": 1})));
    assert!(!ok(json!({"t": "feature", "id": "ok", "n": 0})));
    assert!(!ok(json!({"t": "otro"})));
    assert!(!ok(json!({"id": "x"})));
    assert!(!ok(json!("texto")));
    assert!(!ok(json!({"t": "feature", "id": 7, "n": 1})));
    // Un inválido no llega al acumulador.
    let t = Telemetry::new();
    t.record_ui(&json!({"t": "feature", "id": "a/b", "n": 1}));
    t.record_ui(&json!({"t": "feature", "id": "ok.id", "n": 1}));
    let batches = t.take_batches();
    assert_eq!(batches.len(), 1);
    assert!(batches[0].contains("ok.id") && !batches[0].contains("a/b"));
}

#[test]
fn el_contexto_solo_acepta_valores_permitidos() {
    let t = Telemetry::new();
    t.set_context("en", "simple");
    t.set_context("fr", "ask");
    let app = t.preview().batch.app;
    assert_eq!((app.locale.as_str(), app.ui.as_str()), ("en", "simple"));
}
