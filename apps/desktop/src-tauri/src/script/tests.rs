//! La lógica de la respuesta (traducción de errores, forma de lo que ve la interfaz) se prueba aquí con el
//! motor **en proceso** (`compute`, solo de pruebas); el camino real, por el proceso hijo con el binario de
//! la app, se prueba en `tests/script_worker.rs` (`current_exe` aquí es el binario de pruebas).

use super::run::{RunReply, reply};
use super::text::{view, worker_view};
use serde_json::{Map, json};
use tlaku_doc::Document;
use tlaku_script::worker::WorkerError;
use tlaku_script::{ErrorKind, Limits, QuickJsEngine, ScriptError, run_script_with};

fn compute(
    source: &str,
    document: &Document,
    selection: &[String],
    values: &Map<String, serde_json::Value>,
) -> RunReply {
    reply(run_script_with(
        &QuickJsEngine,
        source,
        document,
        selection,
        values,
        &Limits::default(),
    ))
}

const RECT: &str = "tlaku.script({ name: 'Rectángulo', run() { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 }); } });";

#[test]
fn a_script_returns_the_proposed_document_and_leaves_the_original() {
    let doc = Document::default();
    let before = serde_json::to_string(&doc).unwrap();
    let RunReply::Ok {
        name,
        document,
        summary,
        stats,
        ..
    } = compute(RECT, &doc, &[], &Map::new())
    else {
        panic!("debía correr");
    };
    assert_eq!(name, "Rectángulo");
    assert_eq!(document.objects.len(), 1);
    assert_eq!(summary.created, 1);
    assert_eq!(stats.ops, 1);
    assert_eq!(serde_json::to_string(&doc).unwrap(), before);
}

#[test]
fn the_reply_has_the_shape_the_interface_expects() {
    let r = serde_json::to_value(compute(RECT, &Document::default(), &[], &Map::new())).unwrap();
    assert_eq!(r["status"], "ok");
    assert_eq!(r["name"], "Rectángulo");
    assert!(r["document"]["objects"].is_array());
    assert_eq!(r["summary"]["created"], 1);
    assert_eq!(r["stats"]["ops"], 1);
    assert!(r["notes"].as_array().unwrap().is_empty());

    let r =
        serde_json::to_value(compute("nope();", &Document::default(), &[], &Map::new())).unwrap();
    assert_eq!(r["status"], "error");
    assert!(r["error"]["message"].as_str().unwrap().contains("nope"));
    assert_eq!(r["error"]["line"], 1);
}

#[test]
fn an_infinite_loop_comes_back_as_an_error_and_the_design_is_untouched() {
    let doc = Document::default();
    let before = serde_json::to_string(&doc).unwrap();
    let r = serde_json::to_value(compute(
        "tlaku.script({ name: 'x', run() { while (true) {} } });",
        &doc,
        &[],
        &Map::new(),
    ))
    .unwrap();
    assert_eq!(r["status"], "error");
    assert!(r["error"]["message"].as_str().unwrap().contains('2'), "{r}");
    assert_eq!(serde_json::to_string(&doc).unwrap(), before);
}

#[test]
fn fixed_errors_are_translated_in_both_languages() {
    use tlaku_i18n::{Locale, with_locale};
    let cases = [
        ErrorKind::Timeout { limit_ms: 2000 },
        ErrorKind::Memory { limit_mib: 32 },
        ErrorKind::Stack,
        ErrorKind::TooManyOps { max: 1000 },
        ErrorKind::ApiTooNew { api: 2, max: 1 },
        ErrorKind::NoScript,
        ErrorKind::ScriptTwice,
        ErrorKind::BadParam { name: "n".into() },
    ];
    let mut texts: Vec<Vec<String>> = Vec::new();
    // Idioma solo de este hilo: las pruebas corren en paralelo y el global se pisaría.
    for l in [Locale::Es, Locale::En] {
        texts.push(with_locale(l, || {
            cases
                .iter()
                .map(|k| view(&ScriptError::new(k.clone(), "raw")).message)
                .collect()
        }));
    }
    for (es, en) in texts[0].iter().zip(&texts[1]) {
        assert_ne!(es, en, "el mismo texto en los dos idiomas: {es}");
        assert!(!es.contains("desktop.script"), "{es}");
        assert!(!en.contains("desktop.script"), "{en}");
    }
}

#[test]
fn worker_failures_are_translated_in_both_languages_and_name_the_cause() {
    use tlaku_i18n::{Locale, with_locale};
    let cases = [
        WorkerError::TimedOut { limit_ms: 13_000 },
        WorkerError::Crashed {
            code: Some(7),
            signal: None,
        },
        WorkerError::Crashed {
            code: None,
            signal: Some(6),
        },
        WorkerError::BadResponse("x".into()),
        WorkerError::Spawn("no such file".into()),
        WorkerError::Cancelled,
        WorkerError::RequestTooLarge {
            max_bytes: 64 * 1024 * 1024,
        },
    ];
    let mut texts: Vec<Vec<String>> = Vec::new();
    for l in [Locale::Es, Locale::En] {
        texts.push(with_locale(l, || {
            cases.iter().map(|e| worker_view(e).message).collect()
        }));
    }
    for (es, en) in texts[0].iter().zip(&texts[1]) {
        assert_ne!(es, en, "el mismo texto en los dos idiomas: {es}");
        assert!(!es.contains("desktop.script"), "{es}");
        assert!(!en.contains("desktop.script"), "{en}");
        assert!(es.contains("Tu diseño no cambió"), "{es}");
        assert!(en.contains("Your design did not change"), "{en}");
    }
    assert!(texts[0][0].contains("13 s"), "{}", texts[0][0]);
    assert!(texts[0][1].contains("code 7"), "{}", texts[0][1]);
    assert!(texts[0][2].contains("signal 6"), "{}", texts[0][2]);
    assert!(texts[0][4].contains("no such file"), "{}", texts[0][4]);
}

#[test]
fn the_app_never_runs_the_engine_in_its_own_process() {
    // El plan B «correr en proceso» está prohibido (S3 A): ni el motor ni el lote se llaman desde `run.rs`.
    let src = include_str!("run.rs");
    for line in src.lines() {
        let code = line.split("//").next().unwrap_or("");
        for bad in ["QuickJsEngine", "run_script_with", "run_script("] {
            assert!(!code.contains(bad), "run.rs llama a `{bad}`: {line}");
        }
    }
}

#[test]
fn the_commands_use_snake_case_arguments() {
    // El modo simulado de la interfaz no detecta este error (regla del proyecto).
    let src = include_str!("run.rs");
    for name in ["script_inspect", "script_run"] {
        let at = src.find(&format!("pub async fn {name}")).unwrap();
        let before = &src[..at];
        let attr = before.rfind("#[tauri::command").unwrap();
        assert!(
            before[attr..].starts_with("#[tauri::command(rename_all = \"snake_case\")]"),
            "{name} debe llevar #[tauri::command(rename_all = \"snake_case\")]"
        );
    }
}

#[test]
fn the_my_scripts_commands_use_snake_case_arguments_and_stay_off_the_tablet() {
    let src = include_str!("mine.rs");
    for name in [
        "script_mine_list",
        "script_mine_load",
        "script_mine_save",
        "script_mine_delete",
    ] {
        let at = src.find(&format!("pub async fn {name}")).unwrap();
        let before = &src[..at];
        let attr = before.rfind("#[tauri::command").unwrap();
        assert!(
            before[attr..].starts_with("#[tauri::command(rename_all = \"snake_case\")]"),
            "{name} debe llevar #[tauri::command(rename_all = \"snake_case\")]"
        );
        // Tocan el disco de la computadora: la tablet no los pide (tiene sus propios guardados).
        assert!(!crate::design_remote::dispatch::is_allowed(name), "{name}");
    }
}

#[test]
fn scripts_never_reach_the_machine_and_only_the_two_commands_reach_the_tablet() {
    // Ni un solo nombre de máquina en el código del módulo (se ignoran los comentarios).
    for (file, src) in [
        ("mod.rs", include_str!("mod.rs")),
        ("run.rs", include_str!("run.rs")),
        ("mine.rs", include_str!("mine.rs")),
        ("remote.rs", include_str!("remote.rs")),
        ("text.rs", include_str!("text.rs")),
    ] {
        for (n, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for bad in [
                "crate::machine",
                "ActiveMachine",
                "tlaku_grbl",
                "tlaku_ruida",
                "tlaku_lhymicro",
                "tlaku_galvo",
                "tlaku_emu",
                "mcp_bridge",
                "design_remote",
            ] {
                assert!(!code.contains(bad), "{file}:{}: `{bad}`", n + 1);
            }
        }
    }
    // La tablet puede pedir exactamente estos dos (S3-B, con el proceso aislado y el tope de tamaño).
    for cmd in ["script_run", "script_inspect"] {
        assert!(
            crate::design_remote::dispatch::is_allowed(cmd),
            "{cmd} debe estar en la lista de la tablet"
        );
    }
}

const GRID: &str =
    include_str!("../../../src/features/scripts/examples/rejilla-numerada.tlakuscript");

#[test]
fn the_form_values_reach_the_script_and_are_bounded_in_rust() {
    let values = json!({"cols": 2, "rows": 1, "size": 9999})
        .as_object()
        .cloned()
        .unwrap();
    let RunReply::Ok { summary, stats, .. } = compute(GRID, &Document::default(), &[], &values)
    else {
        panic!("debía correr");
    };
    // 2 x 1 celdas, cuadrado y número: 4 operaciones; el lado se acotó al máximo del script (200 mm).
    assert_eq!((summary.ops, stats.ops), (4, 4));
    // Un valor del tipo equivocado vuelve como error traducido, sin tocar nada.
    let bad = json!({"cols": "dos"}).as_object().cloned().unwrap();
    let r = serde_json::to_value(compute(GRID, &Document::default(), &[], &bad)).unwrap();
    assert_eq!(r["status"], "error");
    assert!(
        r["error"]["message"].as_str().unwrap().contains("cols"),
        "{r}"
    );
}

#[test]
fn inspect_gives_the_form_declaration() {
    use tlaku_script::ScriptEngine;
    let meta = QuickJsEngine.inspect(GRID, &Limits::default()).unwrap();
    let r = serde_json::to_value(&meta).unwrap();
    assert_eq!(r["name_en"], "Numbered grid");
    assert_eq!(r["params"].as_array().unwrap().len(), 9);
    assert_eq!(r["params"][0]["key"], "cols");
    assert_eq!(r["params"][0]["type"], "integer");
    assert_eq!(r["params"][0]["default"], 4);
}

#[test]
fn the_tablet_size_limits_are_checked_before_anything_runs() {
    use super::remote::within_limits;
    let doc = Document::default();
    let values = json!({"a": 1}).as_object().cloned().unwrap();
    assert!(within_limits(RECT, Some(&doc), &[], Some(&values)));
    assert!(!within_limits(
        &"x".repeat(65 * 1024),
        Some(&doc),
        &[],
        None
    ));
    let many: Vec<String> = (0..=crate::edit::cut_preview::MAX_OBJECTS)
        .map(|i| format!("o{i}"))
        .collect();
    assert!(!within_limits(RECT, Some(&doc), &many, None));
    let big: serde_json::Map<String, serde_json::Value> =
        (0..65).map(|i| (format!("k{i}"), json!(i))).collect();
    assert!(!within_limits(RECT, Some(&doc), &[], Some(&big)));
}
