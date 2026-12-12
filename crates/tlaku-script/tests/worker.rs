//! El motor en un proceso hijo (`worker.rs`, S3 etapa A): lo mismo que en proceso, y un hijo colgado,
//! caído, enorme o con basura no cuelga ni tumba al padre. El hijo es `tlaku-script-worker`, con
//! modos de fallo que se eligen con el primer argumento.

use serde_json::{Map, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tlaku_doc::Document;
use tlaku_script::worker::{
    MAX_RESPONSE_BYTES, Request, Response, WorkerError, run_in_child, run_in_child_cancellable,
};
use tlaku_script::{ErrorKind, Limits, QuickJsEngine, ScriptEngine, ScriptError, run_script_with};

const EXE: &str = env!("CARGO_BIN_EXE_tlaku-script-worker");
const GRID: &str = include_str!(
    "../../../apps/desktop/src/features/scripts/examples/rejilla-numerada.tlakuscript"
);
const RECT: &str = "tlaku.script({ name: 'R', run() { tlaku.ops.addShape({ shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 }); } });";
const SECS5: Duration = Duration::from_secs(5);

fn run_request(source: &str) -> Request {
    Request::Run {
        source: source.into(),
        document: Box::new(Document::default()),
        selection: vec![],
        values: Map::new(),
        bed_mm: None,
    }
}

fn ask(mode: &[&str], request: &Request, deadline: Duration) -> Result<Response, WorkerError> {
    run_in_child(Path::new(EXE), mode, request, deadline)
}

#[test]
fn inspect_through_the_child_is_the_same_as_in_process() {
    let here = QuickJsEngine.inspect(GRID, &Limits::default()).unwrap();
    let request = Request::Inspect {
        source: GRID.into(),
    };
    let Ok(Response::Inspect(Ok(there))) = ask(&[], &request, SECS5) else {
        panic!("debía responder inspect");
    };
    assert_eq!(there, here);
    assert_eq!(there.params.len(), 9);
}

#[test]
fn run_with_params_through_the_child_is_the_same_as_in_process() {
    let values = json!({"cols": 3, "rows": 2, "size": 12})
        .as_object()
        .cloned()
        .unwrap();
    let doc = Document::default();
    let here =
        run_script_with(&QuickJsEngine, GRID, &doc, &[], &values, &Limits::default()).unwrap();
    let request = Request::Run {
        source: GRID.into(),
        document: Box::new(doc),
        selection: vec![],
        values,
        bed_mm: None,
    };
    let Ok(Response::Run(Ok(there))) = ask(&[], &request, SECS5) else {
        panic!("debía responder run");
    };
    assert_eq!(there.summary, here.summary);
    assert_eq!(there.summary.ops, 3 * 2 * 2);
    assert_eq!(there.notes, here.notes);
    assert_eq!(there.meta, here.meta);
    // Los ids de los objetos nuevos son al azar: se compara todo lo demás.
    let strip = |d: &Document| {
        let mut v = serde_json::to_value(d).unwrap();
        for o in v["objects"].as_array_mut().unwrap() {
            o.as_object_mut().unwrap().remove("id");
        }
        v
    };
    assert_eq!(strip(&there.document), strip(&here.document));
}

#[test]
fn a_script_error_comes_back_as_a_script_error_with_its_line() {
    // El bucle infinito lo corta el propio motor (2 s): el hijo responde con el error, no se mata.
    let started = Instant::now();
    let src = "tlaku.script({ name: 'x', run() { while (true) {} } });";
    let Ok(Response::Run(Err(e))) = ask(&[], &run_request(src), Duration::from_secs(10)) else {
        panic!("debía responder un error del script");
    };
    assert!(matches!(e.kind, ErrorKind::Timeout { .. }), "{e:?}");
    assert!(e.line.is_some());
    assert!(started.elapsed() < Duration::from_secs(6));
    // Y una regex catastrófica también la corta el motor.
    let src = "tlaku.script({ name: 'x', run() { /(a+)+$/.test('a'.repeat(80) + 'b'); } });";
    let Ok(Response::Run(Err(e))) = ask(&[], &run_request(src), Duration::from_secs(10)) else {
        panic!("debía responder un error del script");
    };
    assert!(matches!(e.kind, ErrorKind::Timeout { .. }), "{e:?}");
}

#[test]
fn a_hung_child_is_killed_near_the_deadline() {
    let started = Instant::now();
    let r = ask(&["hang"], &run_request(RECT), Duration::from_millis(600));
    let took = started.elapsed();
    assert_eq!(r.unwrap_err(), WorkerError::TimedOut { limit_ms: 600 });
    assert!(took >= Duration::from_millis(600), "{took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn a_child_that_stays_alive_after_answering_is_also_killed() {
    let started = Instant::now();
    let r = ask(
        &["hang_after_reply"],
        &run_request(RECT),
        Duration::from_millis(800),
    );
    assert!(matches!(r, Err(WorkerError::TimedOut { .. })), "{r:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_slow_but_in_time_child_is_waited_for() {
    let r = ask(&["slow_ok"], &run_request(RECT), SECS5);
    assert!(matches!(r, Ok(Response::Run(Ok(_)))), "{r:?}");
}

#[test]
fn a_child_that_dies_is_reported_as_an_unexpected_end() {
    let e = ask(&["abort"], &run_request(RECT), SECS5).unwrap_err();
    let WorkerError::Crashed { code, signal } = e.clone() else {
        panic!("{e:?}");
    };
    // En Unix muere por la señal SIGABRT; en Windows sale con un código.
    assert!(
        signal.is_some() || code.is_some_and(|c| c != 0),
        "{code:?} {signal:?}"
    );
    assert!(e.to_string().contains("unexpectedly"));

    let e = ask(&["exit7"], &run_request(RECT), SECS5).unwrap_err();
    assert_eq!(
        e,
        WorkerError::Crashed {
            code: Some(7),
            signal: None
        }
    );
}

#[test]
fn garbage_and_huge_replies_do_not_hang_the_parent() {
    let e = ask(&["garbage"], &run_request(RECT), SECS5).unwrap_err();
    assert!(matches!(e, WorkerError::BadResponse(_)), "{e:?}");

    let started = Instant::now();
    let e = ask(&["huge"], &run_request(RECT), Duration::from_secs(20)).unwrap_err();
    let WorkerError::BadResponse(m) = e else {
        panic!("{e:?}");
    };
    assert!(m.contains(&MAX_RESPONSE_BYTES.to_string()), "{m}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn an_unreadable_request_is_rejected_by_the_child_with_a_message() {
    // Se le manda a mano un JSON que no es una petición (el cliente siempre manda una válida).
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(EXE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"nope\":1}")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let r: Response = serde_json::from_slice(&out.stdout).unwrap();
    assert!(matches!(r, Response::Rejected(_)), "{r:?}");
}

#[test]
fn cancelling_kills_the_child() {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        flag.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let r = run_in_child_cancellable(
        Path::new(EXE),
        &["hang"],
        &run_request(RECT),
        Duration::from_secs(30),
        Some(&cancel),
    );
    t.join().unwrap();
    assert_eq!(r.unwrap_err(), WorkerError::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_missing_executable_is_a_clear_spawn_error() {
    let r = run_in_child(
        Path::new("/no/such/tlaku-worker"),
        &[],
        &run_request(RECT),
        SECS5,
    );
    assert!(matches!(r, Err(WorkerError::Spawn(_))), "{r:?}");
}

#[test]
fn many_killed_children_do_not_pile_up() {
    // `run_in_child` espera (`wait`) al hijo antes de volver: 20 muertes seguidas terminan rápido y bien.
    for _ in 0..20 {
        let r = ask(&["hang"], &run_request(RECT), Duration::from_millis(60));
        assert!(matches!(r, Err(WorkerError::TimedOut { .. })));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_system_memory_cap_stops_a_runaway_child() {
    // `alloc` pide 2 GiB y el tope de 1 GiB (RLIMIT_AS) lo aborta. (Solo corre en Linux.)
    let r = ask(&["alloc"], &run_request(RECT), SECS5).unwrap_err();
    assert!(matches!(r, WorkerError::Crashed { .. }), "{r:?}");
}

#[test]
fn error_kinds_survive_the_trip() {
    for kind in [
        ErrorKind::Syntax,
        ErrorKind::Runtime,
        ErrorKind::Timeout { limit_ms: 2000 },
        ErrorKind::Memory { limit_mib: 32 },
        ErrorKind::Stack,
        ErrorKind::TooManyOps { max: 1000 },
        ErrorKind::TooBig {
            what: "script",
            max_bytes: 65536,
        },
        ErrorKind::TooBig {
            what: "operations",
            max_bytes: 4194304,
        },
        ErrorKind::ApiTooNew { api: 2, max: 1 },
        ErrorKind::NoScript,
        ErrorKind::ScriptTwice,
        ErrorKind::BadScript,
        ErrorKind::BadParam { name: "n".into() },
        ErrorKind::BadOp,
        ErrorKind::Batch,
        ErrorKind::BatchTimeout { limit_ms: 10000 },
        ErrorKind::Internal,
    ] {
        let e = ScriptError::new(kind, "msg").at(Some(3), Some(9));
        let back: ScriptError = serde_json::from_value(serde_json::to_value(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }
}

#[test]
fn deadlines_follow_the_engine_limits() {
    let l = Limits::default();
    let inspect = Request::Inspect {
        source: String::new(),
    };
    assert_eq!(inspect.deadline(&l), Duration::from_millis(1500));
    assert_eq!(run_request("").deadline(&l), Duration::from_secs(13));
}

#[test]
fn the_bed_size_crosses_the_child_in_its_own_field() {
    let src = "tlaku.script({ name: 'Cama', run() { const b = tlaku.doc.bed_mm; \
               tlaku.ops.addShape({ id: 'c', shape: 'rect', at: [0, 0], w_mm: b === null ? 1 : b[0], h_mm: b === null ? 1 : b[1] }); } });";
    let run = |bed_mm: Option<[f64; 2]>| {
        let request = Request::Run {
            source: src.into(),
            document: Box::new(Document::default()),
            selection: vec![],
            values: Map::new(),
            bed_mm,
        };
        let Ok(Response::Run(Ok(r))) = ask(&[], &request, SECS5) else {
            panic!("debía responder run");
        };
        let b = r.document.objects[0].bounds().unwrap();
        (b.max.x - b.min.x, b.max.y - b.min.y)
    };
    assert_eq!(run(Some([300.0, 200.0])), (300.0, 200.0));
    // Sin cama (o con una absurda) el script ve `null`: el rectángulo de 1 x 1.
    assert_eq!(run(None), (1.0, 1.0));
    assert_eq!(run(Some([0.0, 3.0])), (1.0, 1.0));
    // Un mensaje sin el campo (como el de antes) también se entiende.
    let old = serde_json::json!({"run": {"source": src, "document": Document::default(), "selection": []}});
    let parsed: Request = serde_json::from_value(old).unwrap();
    let Request::Run { bed_mm, .. } = parsed else {
        panic!()
    };
    assert_eq!(bed_mm, None);
}
