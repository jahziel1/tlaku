//! El contrato del script: `tlaku.script`, `tlaku.doc`, `tlaku.ops.*`, ids, errores con línea.

mod common;

use common::*;
use tlaku_doc::Document;
use tlaku_mcp::design_ops::{AllowedDirs, Batch, parse_ops};
use tlaku_script::{ErrorKind, Limits, QuickJsEngine, ScriptEngine};

#[test]
fn a_simple_script_adds_one_shape() {
    let r = run("tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 });").unwrap();
    assert_eq!(r.summary.ops, 1);
    assert_eq!(r.summary.created, 1);
    assert_eq!(r.document.objects.len(), 1);
    assert_eq!(r.meta.name, "prueba");
    assert_eq!(r.meta.api, 1);
}

#[test]
fn the_original_document_is_never_touched() {
    let doc = base_doc();
    let before = json_of(&doc);
    let r = run_on(
        &script("tlaku.ops.delete({ ids: 'base' }); tlaku.ops.addShape({ shape: 'circle', at: [0, 0], d_mm: 4 });"),
        &doc,
        &[],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(json_of(&doc), before);
    assert_eq!(r.summary.deleted, 1);
    assert_eq!(r.summary.created, 1);
    assert!(r.document.object("base").is_none());
}

#[test]
fn ops_return_ids_that_later_ops_can_use() {
    let r = run(
        "const a = tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 });\n\
         tlaku.ops.transform({ ids: a, rotate_deg: 15 });\n\
         const b = tlaku.ops.addText({ text: 'Hola', size_mm: 5, at: [0, 20] });\n\
         tlaku.ops.setLayer({ ids: [a, b], layer: 'Grabado' });\n\
         if (typeof a !== 'string' || a === b) throw new Error('ids');",
    )
    .unwrap();
    assert_eq!(r.summary.created, 2);
    assert_eq!(r.document.objects.len(), 2);
}

#[test]
fn generated_ids_do_not_collide_with_the_document_or_with_the_script() {
    let doc = run_on(
        &script("tlaku.ops.addShape({ id: 's_1', shape: 'rect', at: [0, 0], w_mm: 1, h_mm: 1 });"),
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap()
    .document;
    let r = run_on(
        &script(
            "const a = tlaku.ops.addShape({ shape: 'rect', at: [5, 0], w_mm: 1, h_mm: 1 });\n\
             const b = tlaku.ops.addShape({ id: 's_3', shape: 'rect', at: [10, 0], w_mm: 1, h_mm: 1 });\n\
             const c = tlaku.ops.addShape({ shape: 'rect', at: [15, 0], w_mm: 1, h_mm: 1 });\n\
             const d = tlaku.ops.addShape({ shape: 'rect', at: [20, 0], w_mm: 1, h_mm: 1 });\n\
             if (new Set([a, b, c, d, 's_1']).size !== 5) throw new Error('ids repetidos: ' + [a, b, c, d]);",
        ),
        &doc,
        &[],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(r.document.objects.len(), 5);
}

#[test]
fn duplicate_with_one_copy_chains_and_with_many_returns_null() {
    let r = run(
        "const a = tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 4, h_mm: 4 });\n\
         const b = tlaku.ops.duplicate({ ids: a, offset_mm: [10, 0] });\n\
         if (typeof b !== 'string') throw new Error('count 1 devuelve un id');\n\
         tlaku.ops.transform({ ids: b, scale: 2 });\n\
         const many = tlaku.ops.duplicate({ ids: a, count: 3, offset_mm: [0, 10] });\n\
         if (many !== null) throw new Error('count > 1 devuelve null');",
    )
    .unwrap();
    assert_eq!(r.document.objects.len(), 5);
}

#[test]
fn tlaku_doc_is_read_only_and_describes_the_design() {
    let doc = base_doc();
    let src = script(
        "const d = tlaku.doc;\n\
         if (d.objects.length !== 2) throw new Error('objetos ' + d.objects.length);\n\
         if (d.layers.length < 1) throw new Error('capas');\n\
         if (d.selection.join() !== 'aro') throw new Error('selección ' + d.selection.join());\n\
         if (!Array.isArray(d.bounds_mm)) throw new Error('caja');\n\
         const base = d.objects.find((o) => o.id === 'base');\n\
         if (base.bbox_mm[2] !== 10 || base.kind !== 'vector') throw new Error('base');\n\
         let blocked = 0;\n\
         try { d.objects.push({}); } catch (e) { blocked++; }\n\
         try { d.objects[0].id = 'x'; } catch (e) { blocked++; }\n\
         try { d.selection.push('x'); } catch (e) { blocked++; }\n\
         if (blocked !== 3) throw new Error('el documento no está congelado');\n\
         tlaku.ops.setLayer({ ids: d.selection, layer: 'Marcas' });",
    );
    let r = run_on(&src, &doc, &["aro".to_string()], &Limits::default()).unwrap();
    assert_eq!(r.summary.changed, 1);
}

#[test]
fn doc_does_not_expose_disk_paths_or_points() {
    let src = script("throw new Error(JSON.stringify(tlaku.doc));");
    let e = run_on(&src, &base_doc(), &[], &Limits::default()).unwrap_err();
    assert!(!e.message.contains("path"), "{}", e.message);
    assert!(!e.message.contains("source"), "{}", e.message);
}

#[test]
fn the_batch_equals_what_apply_ops_does_with_the_same_operations() {
    let doc = base_doc();
    let r = run_on(
        &script(
            "tlaku.ops.addShape({ id: 'caja', shape: 'rounded_rect', at: [0, 20], w_mm: 12, h_mm: 8, r_mm: 2, layer: 'Corte' });\n\
             tlaku.ops.addText({ id: 'rotulo', text: 'Hola', size_mm: 5, at: [1, 30], layer: 'Grabado' });\n\
             tlaku.ops.transform({ ids: 'caja', rotate_deg: 10, pivot_mm: [6, 24] });\n\
             tlaku.ops.duplicate({ ids: 'base', offset_mm: [0, -10], new_ids: 'base2' });\n\
             tlaku.ops.boolean({ kind: 'union', a: ['base', 'base2'], result: 'union' });",
        ),
        &doc,
        &[],
        &Limits::default(),
    )
    .unwrap();

    let values: Vec<serde_json::Value> = serde_json::from_str(
        r#"[
        {"op":"add_shape","id":"caja","shape":"rounded_rect","at":[0,20],"w_mm":12,"h_mm":8,"r_mm":2,"layer":"Corte"},
        {"op":"add_text","id":"rotulo","text":"Hola","size_mm":5,"at":[1,30],"layer":"Grabado"},
        {"op":"transform","ids":"caja","rotate_deg":10,"pivot_mm":[6,24]},
        {"op":"duplicate","ids":"base","offset_mm":[0,-10],"new_ids":"base2"},
        {"op":"boolean","kind":"union","a":["base","base2"],"result":"union"}
    ]"#,
    )
    .unwrap();
    let ops = parse_ops(&values).unwrap();
    let allowed = AllowedDirs::default();
    let mut batch = Batch::new(doc.clone(), &allowed);
    batch.run(&ops).unwrap();
    assert_eq!(json_of(&r.document), json_of(&batch.doc));
}

#[test]
fn a_script_that_never_calls_tlaku_script_is_an_error() {
    let e = run_on(
        "const x = 1;",
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::NoScript);
}

#[test]
fn calling_tlaku_script_twice_is_an_error() {
    let src = "tlaku.script({ name: 'a', run() {} });\ntlaku.script({ name: 'b', run() {} });";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ScriptTwice);
    assert_eq!(e.line, Some(2));
}

#[test]
fn a_newer_api_does_not_run() {
    let src = "tlaku.script({ api: 2, name: 'a', run() { throw new Error('no debe correr'); } });";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ApiTooNew { api: 2, max: 1 });
}

#[test]
fn a_malformed_definition_is_a_clear_error() {
    for src in [
        "tlaku.script(5);",
        "tlaku.script({ name: '', run() {} });",
        "tlaku.script({ name: 'a' });",
        "tlaku.script({ name: 'a', description: 3, run() {} });",
        "tlaku.script({ api: 'uno', name: 'a', run() {} });",
    ] {
        let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
        assert_eq!(e.kind, ErrorKind::BadScript, "{src}: {e}");
    }
}

#[test]
fn an_async_run_is_rejected() {
    let src = "tlaku.script({ name: 'a', async run() { } });";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadScript);
}

#[test]
fn inspect_reads_the_declaration_without_running() {
    let src = "tlaku.script({ name: 'Mi script', description: 'Hace algo.', run() { throw new Error('no debe correr'); } });";
    let meta = QuickJsEngine.inspect(src, &Limits::default()).unwrap();
    assert_eq!(meta.name, "Mi script");
    assert_eq!(meta.description, "Hace algo.");
    assert_eq!(meta.api, 1);
}

#[test]
fn inspect_cuts_a_top_level_infinite_loop() {
    let started = std::time::Instant::now();
    let e = QuickJsEngine
        .inspect(
            "while (true) {}\ntlaku.script({ name: 'a', run() {} });",
            &quick(),
        )
        .unwrap_err();
    assert!(matches!(e.kind, ErrorKind::Timeout { .. }), "{e}");
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}

// --- Errores con línea y columna ----------------------------------------------------------

#[test]
fn a_syntax_error_has_line_and_column() {
    let src = "tlaku.script({\n  name: 'a',\n  run() { const x = ; }\n});";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Syntax);
    assert_eq!(e.line, Some(3), "{e:?}");
    assert!(e.column.is_some(), "{e:?}");
}

#[test]
fn a_runtime_error_has_line_and_column() {
    let src = "tlaku.script({\n  name: 'a',\n  run() {\n    const y = 1;\n    nope();\n  },\n});";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Runtime);
    assert_eq!(e.line, Some(5), "{e:?}");
    assert!(e.column.is_some());
    assert!(e.message.contains("nope"), "{}", e.message);
}

#[test]
fn an_invalid_operation_fails_on_its_own_line() {
    let src = "tlaku.script({\n  name: 'a',\n  run() {\n    tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 1, h_mm: 1 });\n\n    tlaku.ops.addShape({ shape: 'rect', ancho: 3 });\n  },\n});";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadOp);
    assert_eq!(e.line, Some(6), "{e:?}");
    assert!(e.message.contains("ancho"), "{}", e.message);
}

#[test]
fn a_failing_operation_when_applying_reports_the_line_of_its_call() {
    // El id no existe: `parse_op` lo acepta y falla al aplicar el lote sobre la copia.
    let src = "tlaku.script({\n  name: 'a',\n  run() {\n    tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 1, h_mm: 1 });\n    tlaku.ops.transform({ ids: 'no_existe', move_mm: [1, 1] });\n  },\n});";
    let doc = base_doc();
    let before = json_of(&doc);
    let e = run_on(src, &doc, &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Batch);
    assert_eq!(e.line, Some(5), "{e:?}");
    assert!(e.message.contains("no_existe"), "{}", e.message);
    assert_eq!(json_of(&doc), before, "un lote que falla no cambia nada");
}

#[test]
fn an_oversized_script_is_refused() {
    let src = format!(
        "// {}\ntlaku.script({{ name: 'a', run() {{}} }});",
        "x".repeat(70 * 1024)
    );
    let e = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert!(
        matches!(e.kind, ErrorKind::TooBig { what: "script", .. }),
        "{e:?}"
    );
}

#[test]
fn a_script_with_no_operations_changes_nothing() {
    let doc = base_doc();
    let r = run_on(&script("// nada"), &doc, &[], &Limits::default()).unwrap();
    assert_eq!(r.summary.ops, 0);
    assert_eq!(json_of(&r.document), json_of(&doc));
}

#[test]
fn the_language_basics_work() {
    // Lo que un script de diseño usa a diario.
    let r = run("const pts = Array.from({ length: 6 }, (_, i) => [Math.cos(i) * 10, Math.sin(i) * 10]);\n\
         const m = new Map(pts.map((p, i) => [i, p]));\n\
         const s = new Set(pts.map((p) => Math.round(p[0])));\n\
         const t = `n=${m.size}/${s.size}`;\n\
         const { a, ...rest } = { a: 1, b: 2, c: 3 };\n\
         class P { constructor(x) { this.x = x; } get d() { return this.x * 2; } }\n\
         const j = JSON.parse(JSON.stringify({ k: [1, 2, 3], t }));\n\
         const re = /^(\\d+)-(\\w+)$/.exec('12-ab');\n\
         if (new P(4).d !== 8 || j.k.length !== 3 || re[2] !== 'ab' || Object.keys(rest).length !== 2) throw new Error('lenguaje');\n\
         tlaku.ops.addShape({ shape: 'polygon', points: pts, closed: true });")
    .unwrap();
    assert_eq!(r.summary.created, 1);
}

/// El script de ejemplo que trae el diálogo (`apps/desktop/src/i18n/*/scripts.ts`, clave `scripts.example`)
/// tiene que funcionar de verdad con el motor real.
#[test]
fn the_dialog_example_script_runs() {
    let src = "tlaku.script({\n  api: 1,\n  name: 'Example rectangle',\n  description: 'Draws a 40 x 20 mm rectangle with its label.',\n  run() {\n    const { ops } = tlaku;\n    const box = ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 40, h_mm: 20 });\n    const label = ops.addText({ text: 'Hello', size_mm: 6, at: [20, 10], align: 'center', valign: 'middle' });\n    ops.transform({ ids: [box, label], move_mm: [10, 10] });\n  },\n});\n";
    let r = run_on(src, &base_doc(), &[], &Limits::default()).unwrap();
    assert_eq!(r.meta.name, "Example rectangle");
    assert_eq!(r.summary.created, 2);
    assert_eq!(r.summary.ops, 3);
}

#[test]
fn errors_report_the_column_of_the_failing_call() {
    // Línea 5, `nope()` empieza en la columna 5.
    let src = "tlaku.script({\n  name: 'a',\n  run() {\n    const y = 1;\n    nope();\n  },\n});";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!((e.line, e.column), (Some(5), Some(5)), "{e:?}");
    assert!(e.to_string().starts_with("line 5, column 5:"), "{e}");
    // Una operación inválida: la columna cae dentro de la llamada (después de la sangría).
    let src = "tlaku.script({\n  name: 'a',\n  run() {\n        tlaku.ops.addShape({ shape: 'rect', ancho: 3 });\n  },\n});";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadOp);
    assert_eq!(e.line, Some(4));
    assert!(e.column.is_some_and(|c| c >= 9), "{e:?}");
    // Un fallo de `params` sale en la línea de `tlaku.script`.
    let src = "\ntlaku.script({ name: 'a', params: { n: { type: 'nada' } }, run() {} });";
    let e = run_on(src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert_eq!((e.line, e.kind), (Some(2), ErrorKind::BadScript));
    assert!(e.column.is_some());
}
