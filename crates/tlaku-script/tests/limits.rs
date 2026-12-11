//! Los topes de la sección 4 del diseño: tiempo, memoria, pila, operaciones. En todos los casos
//! el documento queda intacto y la app puede seguir usándose (otra corrida funciona enseguida).

mod common;

use common::*;
use std::time::{Duration, Instant};
use tlaku_doc::Document;
use tlaku_script::{ErrorKind, Limits};

/// Corre `body` con los límites dados sobre un documento con objetos y comprueba que no cambió.
fn cut(body: &str, limits: &Limits) -> tlaku_script::ScriptError {
    let doc = base_doc();
    let before = json_of(&doc);
    let e = run_on(&script(body), &doc, &[], limits).expect_err("el script debía cortarse");
    assert_eq!(
        json_of(&doc),
        before,
        "el documento no debe cambiar si el script se corta"
    );
    // Y se puede volver a correr algo enseguida.
    let ok = run("tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 1, h_mm: 1 });");
    assert!(ok.is_ok(), "tras un corte la app sigue usable: {ok:?}");
    e
}

#[test]
fn an_infinite_loop_is_cut_at_two_seconds_and_the_design_is_untouched() {
    let started = Instant::now();
    let e = cut(
        "tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 1, h_mm: 1 });\nwhile (true) {}",
        &Limits::default(),
    );
    let took = started.elapsed();
    assert_eq!(e.kind, ErrorKind::Timeout { limit_ms: 2000 }, "{e:?}");
    assert!(
        took >= Duration::from_millis(1900),
        "cortó demasiado pronto: {took:?}"
    );
    assert!(
        took < Duration::from_secs(5),
        "tardó demasiado en cortar: {took:?}"
    );
    // QuickJS no guarda posición para el salto del bucle: la línea es la de la última instrucción con
    // posición (la 2, la llamada anterior) o la del bucle (la 3). Basta con que apunte al cuerpo.
    assert!(
        matches!(e.line, Some(2 | 3)),
        "la línea debe apuntar al cuerpo de run: {e:?}"
    );
}

#[test]
fn an_infinite_loop_cannot_be_caught_with_try_catch() {
    let e = cut(
        "for (;;) { try { while (true) {} } catch (err) { /* el corte no es capturable */ } }",
        &quick(),
    );
    assert!(matches!(e.kind, ErrorKind::Timeout { .. }), "{e:?}");
}

#[test]
fn the_cancel_flag_stops_a_run() {
    let limits = Limits {
        run_time: Duration::from_secs(30),
        ..Limits::default()
    };
    let cancel = limits.cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let started = Instant::now();
    let e = run_on(
        &script("while (true) {}"),
        &Document::default(),
        &[],
        &limits,
    )
    .unwrap_err();
    t.join().unwrap();
    assert!(matches!(e.kind, ErrorKind::Timeout { .. }), "{e:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_huge_string_is_cut() {
    let e = cut(
        "const s = 'x'.repeat(2 ** 30); tlaku.ops.addText({ text: s, size_mm: 5 });",
        &Limits::default(),
    );
    assert!(
        matches!(e.kind, ErrorKind::Runtime | ErrorKind::Memory { .. }),
        "{e:?}"
    );
}

#[test]
fn a_huge_array_is_cut_by_memory() {
    let e = cut(
        "const a = new Array(1e9).fill(0); a.length;",
        &Limits::default(),
    );
    assert!(
        matches!(e.kind, ErrorKind::Memory { .. } | ErrorKind::Runtime),
        "{e:?}"
    );
}

#[test]
fn growing_memory_without_end_is_cut_by_the_memory_limit() {
    let e = cut(
        "const keep = []; for (;;) { keep.push(new Array(10000).fill(1)); }",
        &Limits {
            run_time: Duration::from_secs(20),
            ..Limits::default()
        },
    );
    assert_eq!(e.kind, ErrorKind::Memory { limit_mib: 32 }, "{e:?}");
}

#[test]
fn recursion_without_end_is_cut_by_the_stack_limit() {
    let e = cut(
        "function f(n) { return f(n + 1) + 1; }\nf(0);",
        &Limits::default(),
    );
    assert_eq!(e.kind, ErrorKind::Stack, "{e:?}");
    assert!(e.line.is_some());
}

#[test]
fn a_pathological_regular_expression_is_cut_in_time() {
    let started = Instant::now();
    let e = cut("/(a+)+$/.test('a'.repeat(80) + 'b');", &quick());
    assert!(matches!(e.kind, ErrorKind::Timeout { .. }), "{e:?}");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "la expresión regular no se interrumpió a tiempo: {:?}",
        started.elapsed()
    );
}

#[test]
fn exactly_the_operation_limit_passes_and_one_more_fails() {
    let body = |n: usize| {
        format!(
            "for (let i = 0; i < {n}; i++) tlaku.ops.addShape({{ shape: 'rect', at: [i, 0], w_mm: 0.5, h_mm: 0.5 }});"
        )
    };
    let ok = run(&body(1000)).unwrap();
    assert_eq!(ok.summary.ops, 1000);
    assert_eq!(ok.document.objects.len(), 1000);

    let e = run(&body(1001)).unwrap_err();
    assert_eq!(e.kind, ErrorKind::TooManyOps { max: 1000 }, "{e:?}");
    assert!(e.line.is_some());
}

#[test]
fn the_operation_limit_cannot_be_dodged_by_catching_it() {
    // Capturar el error no registra la operación de más: el lote nunca pasa de 1000.
    let r = run("for (let i = 0; i < 1100; i++) { try { tlaku.ops.addShape({ shape: 'rect', at: [i, 0], w_mm: 1, h_mm: 1 }); } catch (e) {} }")
        .unwrap();
    assert_eq!(r.summary.ops, 1000);
}

#[test]
fn a_grid_of_20_by_20_with_numbers_fits_in_the_limit() {
    // La rejilla numerada del diseño en su peor caso: 800 operaciones.
    let r = run("for (let c = 0; c < 20; c++) for (let r = 0; r < 20; r++) {\n\
           tlaku.ops.addShape({ shape: 'rect', at: [c * 24, r * 24], w_mm: 20, h_mm: 20, layer: 'Corte' });\n\
           tlaku.ops.addText({ text: String(r * 20 + c + 1), size_mm: 8, at: [c * 24 + 10, r * 24 + 10], align: 'center', valign: 'middle', layer: 'Grabado' });\n\
         }")
    .unwrap();
    assert_eq!(r.summary.ops, 800);
    assert_eq!(r.document.objects.len(), 800);
}

#[test]
fn too_many_objects_in_the_document_fail_when_applying() {
    let limits = Limits {
        max_ops: 30_000,
        max_ops_bytes: 64 * 1024 * 1024,
        run_time: Duration::from_secs(20),
        batch_time: Duration::from_secs(60),
        ..Limits::default()
    };
    let e = run_on(
        &script("for (let i = 0; i < 20001; i++) tlaku.ops.addShape({ shape: 'rect', at: [i, 0], w_mm: 1, h_mm: 1 });"),
        &Document::default(),
        &[],
        &limits,
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Batch, "{e:?}");
    assert!(e.message.contains("20000"), "{}", e.message);
}

#[test]
fn the_batch_stops_when_applying_takes_too_long() {
    let limits = Limits {
        batch_time: Duration::from_millis(0),
        ..Limits::default()
    };
    let e = run_on(
        &script("for (let i = 0; i < 50; i++) tlaku.ops.addText({ text: 'Texto largo ' + i, size_mm: 6, at: [0, i * 8] });"),
        &Document::default(),
        &[],
        &limits,
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::BatchTimeout { limit_ms: 0 }, "{e:?}");
}

#[test]
fn a_run_leaves_nothing_behind_for_the_next_one() {
    // Cada corrida es un contexto nuevo: lo que una deja en `globalThis` no lo ve la siguiente.
    run("globalThis.sobra = 42;").unwrap();
    run("if (typeof globalThis.sobra !== 'undefined') throw new Error('se conservó estado');")
        .unwrap();
}
