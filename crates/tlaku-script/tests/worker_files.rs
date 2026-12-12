//! El hijo no crea archivos: con una carpeta temporal propia (`TMPDIR`) vacía antes y después, tanto si
//! responde como si lo matan. Va en su propio archivo (un proceso de pruebas aparte) porque cambia una
//! variable de entorno del proceso y no debe cruzarse con otras pruebas.

use serde_json::Map;
use std::path::Path;
use std::time::Duration;
use tlaku_doc::Document;
use tlaku_script::worker::{Request, Response, WorkerError, run_in_child};

const EXE: &str = env!("CARGO_BIN_EXE_tlaku-script-worker");

fn request() -> Request {
    Request::Run {
        source: "tlaku.script({ name: 'R', run() { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 }); } });".into(),
        document: Box::new(Document::default()),
        selection: vec![],
        values: Map::new(),
        bed_mm: None,
    }
}

#[test]
fn the_child_creates_no_files_even_when_killed() {
    let tmp = std::env::temp_dir().join(format!("tlaku-worker-files-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    // SAFETY: es la única prueba de este archivo, así que ningún otro hilo toca el entorno.
    unsafe {
        for k in ["TMPDIR", "TMP", "TEMP"] {
            std::env::set_var(k, &tmp);
        }
    }
    let count = || std::fs::read_dir(&tmp).unwrap().count();
    assert_eq!(count(), 0);

    let ok = run_in_child(Path::new(EXE), &[], &request(), Duration::from_secs(5));
    assert!(matches!(ok, Ok(Response::Run(Ok(_)))), "{ok:?}");
    assert_eq!(count(), 0, "el hijo dejó archivos tras responder");

    let killed = run_in_child(
        Path::new(EXE),
        &["hang"],
        &request(),
        Duration::from_millis(300),
    );
    assert!(
        matches!(killed, Err(WorkerError::TimedOut { .. })),
        "{killed:?}"
    );
    assert_eq!(count(), 0, "el hijo dejó archivos tras morir");

    let _ = std::fs::remove_dir_all(&tmp);
}
