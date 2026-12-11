//! Pruebas del gancho de pánico: el `at` siempre cumple el esquema y no lleva rutas, y el lote se
//! escribe en la cola de disco en el acto. **Nada toca la carpeta real de la app.**

use super::Telemetry;
use super::crash::{UNKNOWN_AT, crash_at, crash_event};
use super::schema::*;
use super::send::Queue;
use super::tests::{TempDir, schema_json, validate_batch};
use serde_json::Value;

#[test]
fn at_de_nuestro_codigo_es_modulo_y_linea_sin_ruta() {
    assert_eq!(
        crash_at("crates/tlaku-raster/src/scan.rs", 196),
        "tlaku_raster::scan:196"
    );
    assert_eq!(
        crash_at("crates/tlaku-grbl/src/stream/mod.rs", 12),
        "tlaku_grbl::stream:12"
    );
    assert_eq!(crash_at("crates/tlaku-core/src/lib.rs", 3), "tlaku_core:3");
    assert_eq!(
        crash_at("apps/desktop/src-tauri/src/machine/active.rs", 40),
        "tlaku_desktop::machine::active:40"
    );
    assert_eq!(
        crash_at("apps/desktop/src-tauri/src/lib.rs", 7),
        "tlaku_desktop:7"
    );
    // Ruta absoluta (compilación remapeada o de otro equipo): solo cuenta desde `crates/`.
    assert_eq!(
        crash_at(
            "/Users/alguien/dev/tlaku/crates/tlaku-text/src/outline.rs",
            9
        ),
        "tlaku_text::outline:9"
    );
    assert_eq!(
        crash_at(r"C:\build\tlaku\crates\tlaku-svg\src\path.rs", 5),
        "tlaku_svg::path:5"
    );
}

#[test]
fn lo_que_no_es_nuestro_da_other_0() {
    for file in [
        "",
        "/rustc/abc123/library/core/src/option.rs",
        "/Users/x/.cargo/registry/src/index.crates.io-1949/tokio-1.40.0/src/runtime/mod.rs",
        "/Users/x/.cargo/git/checkouts/foo/src/lib.rs",
        "src/main.rs",
        "crates/tlaku-raster/src/scan.txt",
        "crates/otro/src/scan.rs",
        // Caracteres fuera del esquema en el nombre del archivo.
        "crates/tlaku-raster/src/esc án.rs",
    ] {
        assert_eq!(crash_at(file, 10), UNKNOWN_AT, "{file}");
    }
}

#[test]
fn todo_at_cumple_el_esquema() {
    for file in [
        "crates/tlaku-raster/src/scan.rs",
        "crates/tlaku-a/src/b/c/d/e/f/g/h/i.rs",
        "apps/desktop/src-tauri/src/telemetry/mod.rs",
        "/rustc/x/library/std/src/panic.rs",
        "",
    ] {
        let at = crash_at(file, 4_000_000);
        assert!(is_crash_at(&at), "{file} -> {at}");
        assert!(!at.contains('/') && !at.contains('\\'));
    }
    assert!(
        crash_event("crates/tlaku-raster/src/scan.rs", 1)
            .validate()
            .is_ok()
    );
}

#[test]
fn el_cierre_se_escribe_en_la_cola_en_el_acto_y_cumple_el_esquema() {
    let dir = TempDir::new();
    let t = Telemetry::new();
    assert!(t.enable(dir.0.clone()));
    t.record(Event::Feature {
        id: "shapes.rect".into(),
        n: 2,
    });
    t.record_crash_now(crash_event("crates/tlaku-raster/src/scan.rs", 196));

    let lines = Queue::new(&dir.0).load();
    assert_eq!(lines.len(), 1, "un lote en la cola, sin esperar al cierre");
    let batch: Value = serde_json::from_str(&lines[0]).unwrap();
    validate_batch(&schema_json(), &batch).unwrap();
    let events = batch["events"].as_array().unwrap();
    assert!(
        events.iter().any(|e| e["t"] == "crash"
            && e["src"] == "rust"
            && e["at"] == "tlaku_raster::scan:196")
    );
    assert!(events.iter().any(|e| e["t"] == "feature"));
    assert!(
        t.take_batches().is_empty(),
        "lo escrito sale del acumulador"
    );
}

#[test]
fn con_la_telemetria_apagada_el_cierre_no_toca_el_disco() {
    let t = Telemetry::new();
    t.record_crash_now(crash_event("crates/tlaku-raster/src/scan.rs", 1));
    // Solo en memoria (para «Qué datos manda Tlaku»).
    let preview = t.preview();
    assert!(!preview.enabled);
    assert!(
        preview
            .batch
            .events
            .iter()
            .any(|e| matches!(e, Event::Crash { .. }))
    );
}

#[test]
fn un_cierre_invalido_se_ignora() {
    let t = Telemetry::new();
    t.record_crash_now(Event::Crash {
        src: "rust".into(),
        at: "/Users/x/secreto.rs:3".into(),
    });
    assert!(t.preview().batch.events.is_empty());
}

#[test]
fn el_gancho_no_se_bloquea_si_el_candado_esta_tomado() {
    let t = Telemetry::new();
    let guard = t.inner.lock().unwrap();
    // Un pánico con el candado en la mano (mismo hilo): no espera, no se bloquea.
    t.record_crash_now(crash_event("crates/tlaku-raster/src/scan.rs", 1));
    drop(guard);
}

#[test]
fn el_gancho_real_anota_el_pánico_sin_su_mensaje() {
    super::crash::install_panic_hook();
    super::crash::install_panic_hook(); // idempotente
    let result = std::panic::catch_unwind(|| {
        panic!("/Users/alguien/secreto.svg no se pudo abrir");
    });
    assert!(result.is_err());
    let json = serde_json::to_string(&super::global().preview().batch).unwrap();
    assert!(json.contains("\"t\":\"crash\""), "{json}");
    assert!(
        json.contains("tlaku_desktop::telemetry::tests_crash:"),
        "{json}"
    );
    assert!(
        !json.contains("secreto") && !json.contains("/Users"),
        "{json}"
    );
}
