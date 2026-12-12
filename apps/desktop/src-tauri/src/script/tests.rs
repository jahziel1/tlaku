use super::run::{RunReply, compute};
use super::text::view;
use serde_json::{Map, json};
use tlaku_doc::Document;
use tlaku_script::{ErrorKind, ScriptError};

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
    use tlaku_i18n::{Locale, locale, set_locale};
    let previous = locale();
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
    for l in [Locale::Es, Locale::En] {
        set_locale(l);
        texts.push(
            cases
                .iter()
                .map(|k| view(&ScriptError::new(k.clone(), "raw")).message)
                .collect(),
        );
    }
    set_locale(previous);
    for (es, en) in texts[0].iter().zip(&texts[1]) {
        assert_ne!(es, en, "el mismo texto en los dos idiomas: {es}");
        assert!(!es.contains("desktop.script"), "{es}");
        assert!(!en.contains("desktop.script"), "{en}");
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
fn scripts_never_reach_the_machine_or_the_tablet() {
    // Ni un solo nombre de máquina en el código del módulo (se ignoran los comentarios).
    for (file, src) in [
        ("mod.rs", include_str!("mod.rs")),
        ("run.rs", include_str!("run.rs")),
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
    // Y la tablet todavía no puede ejecutar scripts (es S3, con el proceso aislado).
    for cmd in ["script_run", "script_inspect"] {
        assert!(
            !crate::design_remote::dispatch::is_allowed(cmd),
            "{cmd} no debe estar en la lista de la tablet"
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
    use tlaku_script::{Limits, QuickJsEngine, ScriptEngine};
    let meta = QuickJsEngine.inspect(GRID, &Limits::default()).unwrap();
    let r = serde_json::to_value(&meta).unwrap();
    assert_eq!(r["name_en"], "Numbered grid");
    assert_eq!(r["params"].as_array().unwrap().len(), 9);
    assert_eq!(r["params"][0]["key"], "cols");
    assert_eq!(r["params"][0]["type"], "integer");
    assert_eq!(r["params"][0]["default"], 4);
}
