//! Modo en vivo: el servidor MCP frente a un servidor falso del puente de la app (socket real).
//!
//! Cubre el token malo, la app cerrada, el interruptor apagado, abrir una pestaña, aplicar con
//! éxito (la revisión sube), el conflicto (el cambio local no queda), un trabajo en curso,
//! deshacer, abrir en la app, la reconexión y el tiempo de espera.

mod common;

use common::fake_bridge::{FakeBridge, ProposeMode, tab};
use common::{Client, TempDir};
use serde_json::{Value, json};

fn rect(id: &str) -> Value {
    json!({"op": "add_shape", "id": id, "shape": "rect", "w_mm": 20, "h_mm": 10})
}

async fn live(tag: &str, tabs: Vec<common::fake_bridge::FakeTab>) -> (FakeBridge, Client, TempDir) {
    let dir = TempDir::new(&format!("l{tag}"));
    let bridge = FakeBridge::start(tag, tabs).await;
    let c = Client::start_live(&[dir.path()], &bridge.discovery, 5_000).await;
    (bridge, c, dir)
}

async fn open_linked(c: &mut Client) -> String {
    let r = c.ok("tlaku_open_document", json!({"app": true})).await;
    assert_eq!(r["source"], "app", "{r}");
    r["doc_id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn bad_token_is_rejected_with_a_clear_message() {
    let dir = TempDir::new("lbad");
    let bridge = FakeBridge::start_with("bad", vec![tab("t1", "A")], "not-the-token").await;
    let mut c = Client::start_live(&[dir.path()], &bridge.discovery, 5_000).await;
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["live"], false, "{s}");
    assert!(
        s["note"]
            .as_str()
            .unwrap()
            .contains("rejected the connection token"),
        "{s}"
    );
    let e = c.err("tlaku_open_document", json!({"app": true})).await;
    assert!(e.contains("rejected the connection token"), "{e}");
}

#[tokio::test]
async fn closed_app_gives_how_to_open_it() {
    let dir = TempDir::new("lclosed");
    // Sin archivo de descubrimiento.
    let mut c = Client::start_live(&[dir.path()], &dir.join("none.json"), 5_000).await;
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["live"], false);
    assert_eq!(s["tabs"], json!([]));
    assert!(
        s["note"].as_str().unwrap().contains("Tlaku is not open"),
        "{s}"
    );
    for (tool, args) in [
        ("tlaku_open_document", json!({"app": true})),
        ("tlaku_open_in_app", json!({"path": "x.tlaku"})),
    ] {
        let e = c.err(tool, args).await;
        assert!(e.contains("Tlaku is not open"), "{tool}: {e}");
        assert!(e.contains("Connect an AI agent (MCP)"), "{tool}: {e}");
    }
    // Un archivo viejo de una app que se cerró: nadie escucha en el socket.
    let stale = if cfg!(windows) {
        json!({"kind": "pipe", "name": r"\\.\pipe\tlaku-mcp-test-nobody-home"})
    } else {
        json!({"kind": "unix", "path": dir.join("gone.sock").display().to_string()})
    };
    std::fs::write(
        dir.join("stale.json"),
        json!({"version": 1, "pid": 1, "token": "t", "socket": stale}).to_string(),
    )
    .unwrap();
    let mut c = Client::start_live(&[dir.path()], &dir.join("stale.json"), 5_000).await;
    let e = c.err("tlaku_open_document", json!({"app": true})).await;
    assert!(e.contains("Tlaku is not open"), "{e}");
}

/// Archivo de descubrimiento de una app que murió sin limpiar (por ejemplo `kill -9`): el `pid` ya
/// no existe y el archivo del socket quedó en disco, pero nadie escucha.
#[cfg(unix)]
#[tokio::test]
async fn a_leftover_discovery_file_with_a_dead_pid_means_not_open() {
    let dir = TempDir::new("lstale");
    let sock = dir.join("dead.sock");
    // Un socket sin dueño: se cierra el oyente y el archivo queda.
    drop(std::os::unix::net::UnixListener::bind(&sock).unwrap());
    assert!(sock.exists());
    let file = dir.join("stale.json");
    std::fs::write(
        &file,
        json!({"version": 1, "pid": 4_000_000, "token": "t",
               "socket": {"kind": "unix", "path": sock.display().to_string()}})
        .to_string(),
    )
    .unwrap();
    let mut c = Client::start_live(&[dir.path()], &file, 5_000).await;
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["live"], false, "{s}");
    assert!(
        s["note"].as_str().unwrap().contains("Tlaku is not open"),
        "{s}"
    );
    let e = c.err("tlaku_open_document", json!({"app": true})).await;
    assert!(e.contains("Tlaku is not open"), "{e}");
}

#[tokio::test]
async fn live_connection_off_explains_the_switch() {
    let (bridge, mut c, _dir) = live("off", vec![tab("t1", "A")]).await;
    bridge.state.lock().unwrap().hello_error = Some("live_disabled".into());
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["live"], false);
    assert!(
        s["note"]
            .as_str()
            .unwrap()
            .contains("Live connection is off: turn it on in Help > Connect an AI agent (MCP)"),
        "{s}"
    );
    let e = c.err("tlaku_open_document", json!({"app": true})).await;
    assert!(e.contains("Live connection is off"), "{e}");
    // Y otro agente ya conectado.
    bridge.state.lock().unwrap().hello_error = Some("busy".into());
    let e = c.err("tlaku_open_document", json!({"app": true})).await;
    assert!(e.contains("another agent"), "{e}");
}

#[tokio::test]
async fn status_lists_the_tabs() {
    let mut t2 = tab("t2", "Segunda");
    t2.path = Some("/tmp/segunda.tlaku".into());
    t2.job_running = true;
    let (_bridge, mut c, _dir) = live("status", vec![tab("t1", "Primera"), t2]).await;
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["live"], true, "{s}");
    let tabs = s["tabs"].as_array().unwrap();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0]["tab_id"], "t1");
    assert_eq!(tabs[0]["name"], "Primera");
    assert_eq!(tabs[0]["active"], true);
    assert_eq!(tabs[0]["job_running"], false);
    assert_eq!(tabs[0]["revision"], 1);
    assert_eq!(tabs[1]["path"], "/tmp/segunda.tlaku");
    assert_eq!(tabs[1]["job_running"], true);
    assert_eq!(tabs[1]["active"], false);
}

#[tokio::test]
async fn open_linked_loads_the_tab_and_remembers_it() {
    let (bridge, mut c, _dir) = live("open", vec![tab("t1", "A"), tab("t2", "B")]).await;
    // Dejamos un objeto en B desde «el usuario».
    let mut doc = common::fake_bridge::empty_doc();
    doc["objects"] = user_objects().await;
    bridge.user_edit("t2", doc);
    let r = c.ok("tlaku_open_document", json!({"app": true})).await;
    assert_eq!(r["source"], "app");
    assert_eq!(r["linked"]["tab_id"], "t1");
    assert_eq!(r["linked"]["tab_name"], "A");
    assert_eq!(r["linked"]["app_revision"], 1);
    assert_eq!(r["object_count"], 0);
    let r = c
        .ok("tlaku_open_document", json!({"app": true, "tab_id": "t2"}))
        .await;
    assert_eq!(r["linked"]["tab_id"], "t2");
    assert_eq!(r["linked"]["app_revision"], 2);
    assert_eq!(r["object_count"], 1);
    let doc = r["doc_id"].as_str().unwrap();
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["linked"]["tab_id"], "t2");

    let e = c
        .err("tlaku_open_document", json!({"app": true, "tab_id": "zz"}))
        .await;
    assert!(e.contains("no tab 'zz'") && e.contains("t1, t2"), "{e}");
    let e = c
        .err(
            "tlaku_open_document",
            json!({"app": true, "path": "a.tlaku"}),
        )
        .await;
    assert!(e.contains("not both"), "{e}");
    let e = c.err("tlaku_open_document", json!({"tab_id": "t1"})).await;
    assert!(e.contains("only applies with app"), "{e}");
}

/// El campo `objects` de un proyecto con un rectángulo `user_rect` (lo que «dibujó el usuario»).
async fn user_objects() -> Value {
    let dir = TempDir::new("luser");
    let mut c = Client::start(&[dir.path()]).await;
    let d = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [rect("user_rect")]}),
    )
    .await;
    c.ok("tlaku_save_as", json!({"doc_id": d, "path": "u.tlaku"}))
        .await;
    let text = std::fs::read_to_string(dir.join("u.tlaku")).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    v["objects"].clone()
}

#[tokio::test]
async fn numeric_tab_ids_work_too() {
    let mut t = tab("x", "N");
    t.id = json!(7);
    let (bridge, mut c, _dir) = live("num", vec![t]).await;
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["tabs"][0]["tab_id"], "7");
    let r = c
        .ok("tlaku_open_document", json!({"app": true, "tab_id": "7"}))
        .await;
    let doc = r["doc_id"].as_str().unwrap().to_string();
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("r1")]}),
    )
    .await;
    let s = bridge.state.lock().unwrap();
    assert_eq!(s.applied.len(), 1);
    assert_eq!(s.applied[0].tab_id, json!(7));
}

#[tokio::test]
async fn apply_ops_reaches_the_app_and_the_revision_goes_up() {
    let (bridge, mut c, _dir) = live("apply", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "label": "Llavero", "ops": [rect("base")]}),
        )
        .await;
    assert_eq!(r["applied"], true);
    assert_eq!(r["revision"], 1);
    assert_eq!(bridge.object_count("t1"), 1);
    assert_eq!(bridge.tab("t1").revision, 2);
    {
        let s = bridge.state.lock().unwrap();
        assert_eq!(s.applied.len(), 1);
        assert_eq!(s.applied[0].base_revision, 1);
        // La app agrega «Agente: » ella misma: llega solo la etiqueta del lote.
        assert_eq!(s.applied[0].label, "Llavero");
    }
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["linked"]["app_revision"], 2);

    // Un segundo lote se basa en la revisión nueva de la app.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("otro")]}),
    )
    .await;
    let s = bridge.state.lock().unwrap();
    assert_eq!(s.applied[1].base_revision, 2);
    assert!(
        s.applied[1].label.starts_with("add_shape"),
        "{}",
        s.applied[1].label
    );
    assert_eq!(s.tabs[0].revision, 3);
}

#[tokio::test]
async fn dry_run_and_no_op_batches_send_nothing() {
    let (bridge, mut c, _dir) = live("dry", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "dry_run": true, "ops": [rect("base")]}),
        )
        .await;
    assert_eq!(r["applied"], false);
    assert!(bridge.state.lock().unwrap().applied.is_empty());
    assert_eq!(bridge.tab("t1").revision, 1);
}

#[tokio::test]
async fn conflict_discards_the_local_change_and_refreshes_from_the_app() {
    let (bridge, mut c, _dir) = live("conf", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("mio")]}),
    )
    .await;
    // El usuario cambia el diseño en la app (su versión tiene un objeto propio).
    let mut user_doc = bridge.tab("t1").doc;
    user_doc["objects"] = user_objects().await;
    bridge.user_edit("t1", user_doc);
    let app_revision = bridge.tab("t1").revision;

    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("nuevo")]}),
        )
        .await;
    assert!(e.contains("Conflict"), "{e}");
    assert!(e.contains("user changed the design"), "{e}");
    assert!(e.contains("NOT applied"), "{e}");
    assert!(e.contains(&format!("app revision {app_revision}")), "{e}");
    // La app no recibió el lote en conflicto.
    assert_eq!(bridge.state.lock().unwrap().applied.len(), 1);
    // La copia local quedó como la de la app: el cambio local no se confirmó.
    let objs = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    let ids: Vec<&str> = objs["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["user_rect"], "{objs}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["linked"]["app_revision"], app_revision);
    assert_eq!(info["undo_depth"], 0);
    // Y ahora sí puede seguir.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("nuevo")]}),
    )
    .await;
    assert_eq!(bridge.object_count("t1"), 2);
}

#[tokio::test]
async fn job_running_refuses_and_keeps_the_document() {
    let (bridge, mut c, _dir) = live("job", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    bridge.set_job_running("t1", true);
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("base")]}),
        )
        .await;
    assert!(e.contains("running job"), "{e}");
    assert!(e.contains("NOT applied"), "{e}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
    assert_eq!(info["revision"], 0);
    assert_eq!(info["undo_depth"], 0);
    // Termina el trabajo y el mismo lote entra.
    bridge.set_job_running("t1", false);
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("base")]}),
    )
    .await;
    assert_eq!(bridge.object_count("t1"), 1);
}

#[tokio::test]
async fn a_closed_tab_is_explained_and_keeps_the_document() {
    let (bridge, mut c, _dir) = live("gone", vec![tab("t1", "A"), tab("t2", "B")]).await;
    let doc = open_linked(&mut c).await;
    // La pestaña desaparece (el usuario la cerró, o la app se reinició y los ids son otros).
    bridge.close_tab("t1");
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("base")]}),
        )
        .await;
    assert!(e.contains("no longer exists"), "{e}");
    assert!(e.contains("NOT applied"), "{e}");
    assert!(e.contains("tlaku_open_document (app: true)"), "{e}");
    assert!(!e.contains(".."), "frase con doble punto: {e}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
    assert_eq!(info["revision"], 0);
    // Abrir la pestaña que queda funciona.
    let r = c
        .ok("tlaku_open_document", json!({"app": true, "tab_id": "t2"}))
        .await;
    assert_eq!(r["source"], "app", "{r}");
}

#[tokio::test]
async fn other_modifying_tools_also_go_through_the_app() {
    let (bridge, mut c, dir) = live("others", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    c.ok(
        "tlaku_set_layer",
        json!({"doc_id": doc, "layer": "#ff0000", "name": "Rojo", "power_pct": 40}),
    )
    .await;
    assert_eq!(bridge.state.lock().unwrap().applied.len(), 1);
    c.ok(
        "tlaku_generate_part",
        json!({"doc_id": doc, "generator": "box", "params": {}}),
    )
    .await;
    assert!(bridge.state.lock().unwrap().applied.len() >= 2);
    assert!(bridge.object_count("t1") > 0);
    let before = bridge.state.lock().unwrap().applied.len();
    std::fs::write(dir.join("c.png"), common::circle_png(64, 20.0)).unwrap();
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "c.png", "width_mm": 30}),
    )
    .await;
    c.ok(
        "tlaku_import_image",
        json!({"doc_id": doc, "path": "c.png", "width_mm": 30}),
    )
    .await;
    std::fs::write(
        dir.join("d.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="10mm" viewBox="0 0 20 10"><rect width="20" height="10" fill="none" stroke="#ff0000"/></svg>"##,
    )
    .unwrap();
    let objects = bridge.object_count("t1");
    c.ok(
        "tlaku_import_design",
        json!({"doc_id": doc, "path": "d.svg", "width_mm": 40}),
    )
    .await;
    assert_eq!(bridge.object_count("t1"), objects + 1);
    assert_eq!(bridge.state.lock().unwrap().applied.len(), before + 3);
    // Si el usuario cambia algo, cada una de ellas se detiene igual.
    bridge.user_edit("t1", bridge.tab("t1").doc);
    let e = c
        .err(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "#00ff00", "name": "Verde"}),
        )
        .await;
    assert!(e.contains("Conflict"), "{e}");
}

#[tokio::test]
async fn undo_sends_the_previous_state_and_conflicts_like_a_batch() {
    let (bridge, mut c, _dir) = live("undo", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "label": "Rectángulo", "ops": [rect("base")]}),
    )
    .await;
    assert_eq!(bridge.object_count("t1"), 1);
    let u = c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert_eq!(u["undone"], "Rectángulo");
    assert_eq!(bridge.object_count("t1"), 0);
    {
        let s = bridge.state.lock().unwrap();
        assert_eq!(s.applied.len(), 2);
        assert_eq!(s.applied[1].label, "undo: Rectángulo");
    }
    // Otro lote, el usuario cambia, y el deshacer se rechaza sin tocar nada.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("dos")]}),
    )
    .await;
    bridge.user_edit("t1", bridge.tab("t1").doc);
    let before = bridge.tab("t1").revision;
    let e = c.err("tlaku_undo", json!({"doc_id": doc})).await;
    assert!(e.contains("Conflict"), "{e}");
    assert_eq!(bridge.tab("t1").revision, before);
}

#[tokio::test]
async fn failed_undo_keeps_the_batch_undoable() {
    let (bridge, mut c, _dir) = live("undo2", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("base")]}),
    )
    .await;
    bridge.set_job_running("t1", true);
    let e = c.err("tlaku_undo", json!({"doc_id": doc})).await;
    assert!(e.contains("running job"), "{e}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 1);
    assert_eq!(info["undo_depth"], 1);
    assert_eq!(info["revision"], 1);
    bridge.set_job_running("t1", false);
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert_eq!(bridge.object_count("t1"), 0);
}

#[tokio::test]
async fn open_in_app_saves_and_opens_files() {
    let (bridge, mut c, dir) = live("inapp", vec![tab("t1", "A")]).await;

    // Un documento en memoria que nunca se guardó: se guarda en la carpeta permitida.
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("base")]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_open_in_app",
            json!({"doc_id": doc, "save_as": "diseno.tlaku"}),
        )
        .await;
    assert_eq!(r["saved"], true, "{r}");
    assert_eq!(r["focused"], true);
    assert!(dir.join("diseno.tlaku").exists());
    {
        let s = bridge.state.lock().unwrap();
        assert_eq!(s.opened.len(), 1);
        assert!(s.opened[0].ends_with("diseno.tlaku"));
        assert_eq!(s.focused, 1);
    }
    assert_eq!(r["tab_id"], "t2");

    // Sin cambios desde que se guardó: no se vuelve a escribir, solo se abre.
    let r = c.ok("tlaku_open_in_app", json!({"doc_id": doc})).await;
    assert_eq!(r["saved"], false, "{r}");

    // Un archivo de una carpeta permitida.
    std::fs::copy(dir.join("diseno.tlaku"), dir.join("otro.tlaku")).unwrap();
    let r = c
        .ok("tlaku_open_in_app", json!({"path": "otro.tlaku"}))
        .await;
    assert_eq!(r["saved"], false);
    assert!(r["path"].as_str().unwrap().ends_with("otro.tlaku"));

    // Sin carpeta permitida o fuera de ella: se rechaza antes de pedirle nada a la app.
    let opened_before = bridge.state.lock().unwrap().opened.len();
    let outside = std::env::temp_dir().join("tlaku-fuera.tlaku");
    let e = c
        .err(
            "tlaku_open_in_app",
            json!({"path": outside.display().to_string()}),
        )
        .await;
    assert!(e.contains("outside the allowed folders"), "{e}");
    let doc2 = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc2, "ops": [rect("x")]}),
    )
    .await;
    let e = c
        .err(
            "tlaku_open_in_app",
            json!({"doc_id": doc2, "save_as": outside.display().to_string()}),
        )
        .await;
    assert!(e.contains("outside the allowed folders"), "{e}");
    assert_eq!(bridge.state.lock().unwrap().opened.len(), opened_before);

    // Pide exactamente uno.
    let e = c.err("tlaku_open_in_app", json!({})).await;
    assert!(e.contains("exactly one"), "{e}");
}

#[tokio::test]
async fn open_in_app_of_a_live_document_only_focuses() {
    let (bridge, mut c, _dir) = live("focus", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    let r = c.ok("tlaku_open_in_app", json!({"doc_id": doc})).await;
    assert_eq!(r["tab_id"], "t1");
    assert_eq!(r["saved"], false);
    let s = bridge.state.lock().unwrap();
    assert!(s.opened.is_empty());
    assert_eq!(s.focused, 1);
}

#[tokio::test]
async fn reconnects_after_the_connection_drops() {
    let (bridge, mut c, _dir) = live("recon", vec![tab("t1", "A")]).await;
    let doc = open_linked(&mut c).await;
    assert_eq!(bridge.state.lock().unwrap().connections, 1);
    bridge.kick_connections();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    // La consulta se repite sola con una conexión nueva.
    let s = c.ok("tlaku_app_status", json!({})).await;
    assert_eq!(s["live"], true);
    assert_eq!(bridge.state.lock().unwrap().connections, 2);
    // Y un lote de edición también sale.
    bridge.kick_connections();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("base")]}),
    )
    .await;
    assert_eq!(bridge.object_count("t1"), 1);
}

#[tokio::test]
async fn an_unanswered_batch_times_out_and_is_not_confirmed() {
    let dir = TempDir::new("ltime");
    let bridge = FakeBridge::start("time", vec![tab("t1", "A")]).await;
    let mut c = Client::start_live(&[dir.path()], &bridge.discovery, 400).await;
    let doc = open_linked(&mut c).await;
    bridge.state.lock().unwrap().stall = true;
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("base")]}),
        )
        .await;
    assert!(e.contains("did not answer"), "{e}");
    assert!(e.contains("NOT applied"), "{e}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
    assert_eq!(info["revision"], 0);
}

#[tokio::test]
async fn file_mode_documents_are_not_touched_by_the_app() {
    let (bridge, mut c, _dir) = live("plain", vec![tab("t1", "A")]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("base")]}),
    )
    .await;
    assert!(bridge.state.lock().unwrap().applied.is_empty());
    assert_eq!(bridge.state.lock().unwrap().connections, 0);
}

// ---------------------------------------------------------------------------------------------
// Modo propuesta (`propose: true` + `tlaku_propose_in_app`)
// ---------------------------------------------------------------------------------------------

async fn open_proposal(c: &mut Client) -> String {
    let r = c
        .ok("tlaku_open_document", json!({"app": true, "propose": true}))
        .await;
    assert_eq!(r["linked"]["proposal_mode"], true, "{r}");
    r["doc_id"].as_str().unwrap().to_string()
}

async fn object_ids(c: &mut Client, doc: &str) -> Vec<String> {
    let objs = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    objs["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn proposal_mode_keeps_edits_local_until_the_user_applies_them() {
    let (bridge, mut c, _dir) = live("pa", vec![tab("t1", "A")]).await;
    let doc = open_proposal(&mut c).await;
    // Los lotes no llegan a la app: se quedan en la copia local.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "label": "dos piezas", "ops": [rect("a"), rect("b")]}),
    )
    .await;
    assert!(bridge.state.lock().unwrap().applied.is_empty());
    assert_eq!(bridge.object_count("t1"), 0);
    assert_eq!(bridge.tab("t1").revision, 1);

    let r = c
        .ok(
            "tlaku_propose_in_app",
            json!({"doc_id": doc, "label": "dos piezas", "wait_s": 30}),
        )
        .await;
    assert_eq!(r["decision"], "applied", "{r}");
    assert_eq!(r["app_revision"], 2);
    {
        let s = bridge.state.lock().unwrap();
        assert_eq!(s.proposals.len(), 1);
        assert_eq!(s.proposals[0].base_revision, 1);
        assert_eq!(s.proposals[0].label, "dos piezas");
        assert_eq!(s.proposals[0].timeout_s, 30);
        assert!(s.focused >= 1, "la ventana se trae al frente");
        assert!(s.applied.is_empty(), "no pasó por apply_document");
    }
    assert_eq!(bridge.object_count("t1"), 2);
    // La copia local queda igual que la app y vinculada a su revisión nueva.
    assert_eq!(object_ids(&mut c, &doc).await, ["a", "b"]);
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["linked"]["app_revision"], 2);
    assert_eq!(info["linked"]["proposal_mode"], true);

    // Sin cambios nuevos no hay nada que proponer.
    let e = c.err("tlaku_propose_in_app", json!({"doc_id": doc})).await;
    assert!(e.contains("Nothing to propose"), "{e}");
    // Una segunda ronda se basa en la revisión nueva.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("c")]}),
    )
    .await;
    let r = c.ok("tlaku_propose_in_app", json!({"doc_id": doc})).await;
    assert_eq!(r["decision"], "applied");
    let s = bridge.state.lock().unwrap();
    assert_eq!(s.proposals[1].base_revision, 2);
    assert_eq!(s.proposals[1].timeout_s, 120, "120 s por omisión");
    assert!(
        s.proposals[1].label.starts_with("add_shape"),
        "{}",
        s.proposals[1].label
    );
}

#[tokio::test]
async fn a_discarded_or_expired_proposal_resets_the_local_copy_to_the_app() {
    for (mode, decision) in [
        (ProposeMode::Discard, "discarded"),
        (ProposeMode::Expire, "expired"),
    ] {
        let (bridge, mut c, _dir) = live(decision, vec![tab("t1", "A")]).await;
        bridge.state.lock().unwrap().propose_mode = mode;
        let doc = open_proposal(&mut c).await;
        c.ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("a")]}),
        )
        .await;
        assert_eq!(object_ids(&mut c, &doc).await, ["a"]);
        let r = c.ok("tlaku_propose_in_app", json!({"doc_id": doc})).await;
        assert_eq!(r["decision"], decision, "{r}");
        assert!(
            r["note"].as_str().unwrap().contains("reset to the app's"),
            "{r}"
        );
        // La app no cambió y la copia vuelve a ser la suya.
        assert_eq!(bridge.object_count("t1"), 0);
        assert_eq!(bridge.tab("t1").revision, 1);
        assert!(object_ids(&mut c, &doc).await.is_empty());
        let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
        assert_eq!(info["linked"]["app_revision"], 1);
        assert_eq!(
            info["linked"]["proposal_mode"], true,
            "sigue en modo propuesta"
        );
        // Y se puede volver a intentar.
        c.ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("b")]}),
        )
        .await;
        bridge.state.lock().unwrap().propose_mode = ProposeMode::Apply;
        let r = c.ok("tlaku_propose_in_app", json!({"doc_id": doc})).await;
        assert_eq!(r["decision"], "applied");
        assert_eq!(bridge.object_count("t1"), 1);
    }
}

#[tokio::test]
async fn the_call_waits_for_the_users_decision() {
    for decision in ["applied", "discarded"] {
        let (bridge, mut c, _dir) = live("w", vec![tab("t1", "A")]).await;
        bridge.state.lock().unwrap().propose_mode = ProposeMode::Wait;
        let doc = open_proposal(&mut c).await;
        c.ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect("a")]}),
        )
        .await;
        let (r, ()) = tokio::join!(
            c.ok("tlaku_propose_in_app", json!({"doc_id": doc, "wait_s": 60})),
            async {
                bridge.wait_for_proposal().await;
                // El usuario tarda: la llamada sigue esperando.
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                assert!(bridge.state.lock().unwrap().proposal_open);
                bridge.decide(decision);
            }
        );
        assert_eq!(r["decision"], decision, "{r}");
        assert_eq!(
            bridge.object_count("t1"),
            usize::from(decision == "applied")
        );
    }
}

#[tokio::test]
async fn the_user_editing_meanwhile_expires_the_proposal_and_the_copy_follows_the_app() {
    let (bridge, mut c, _dir) = live("pe", vec![tab("t1", "A")]).await;
    bridge.state.lock().unwrap().propose_mode = ProposeMode::Wait;
    let doc = open_proposal(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("mio")]}),
    )
    .await;
    let user = user_objects().await;
    let (r, ()) = tokio::join!(
        c.ok("tlaku_propose_in_app", json!({"doc_id": doc})),
        async {
            bridge.wait_for_proposal().await;
            let mut user_doc = bridge.tab("t1").doc;
            user_doc["objects"] = user.clone();
            bridge.user_edit("t1", user_doc);
        }
    );
    assert_eq!(r["decision"], "expired", "{r}");
    assert!(
        r["note"].as_str().unwrap().contains("changed the design"),
        "{r}"
    );
    assert_eq!(object_ids(&mut c, &doc).await, ["user_rect"]);
    assert_eq!(bridge.object_count("t1"), 1, "lo del usuario se conserva");
}

#[tokio::test]
async fn proposing_after_the_user_changed_the_design_is_a_conflict() {
    let (bridge, mut c, _dir) = live("pc", vec![tab("t1", "A")]).await;
    let doc = open_proposal(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("mio")]}),
    )
    .await;
    let mut user_doc = bridge.tab("t1").doc;
    user_doc["objects"] = user_objects().await;
    bridge.user_edit("t1", user_doc);
    let e = c.err("tlaku_propose_in_app", json!({"doc_id": doc})).await;
    assert!(e.contains("Conflict"), "{e}");
    assert!(e.contains("NOT applied"), "{e}");
    assert_eq!(object_ids(&mut c, &doc).await, ["user_rect"]);
}

#[tokio::test]
async fn proposal_errors_are_clear_and_keep_the_local_edits() {
    let (bridge, mut c, _dir) = live("pj", vec![tab("t1", "A")]).await;
    let doc = open_proposal(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("a")]}),
    )
    .await;
    // Un trabajo en curso en esa pestaña.
    bridge.set_job_running("t1", true);
    let e = c.err("tlaku_propose_in_app", json!({"doc_id": doc})).await;
    assert!(e.contains("running job"), "{e}");
    assert!(e.contains("keeps your local edits"), "{e}");
    assert_eq!(object_ids(&mut c, &doc).await, ["a"]);
    bridge.set_job_running("t1", false);
    // La pestaña se cerró.
    bridge.close_tab("t1");
    let e = c.err("tlaku_propose_in_app", json!({"doc_id": doc})).await;
    assert!(e.contains("no longer exists"), "{e}");
}

#[tokio::test]
async fn proposing_needs_a_document_in_proposal_mode() {
    let (_bridge, mut c, _dir) = live("pm", vec![tab("t1", "A")]).await;
    // Documento de archivo.
    let file = c.open_empty().await;
    let e = c.err("tlaku_propose_in_app", json!({"doc_id": file})).await;
    assert!(e.contains("not linked"), "{e}");
    // Documento en vivo normal: ya llega todo a la app.
    let live_doc = open_linked(&mut c).await;
    let e = c
        .err("tlaku_propose_in_app", json!({"doc_id": live_doc}))
        .await;
    assert!(e.contains("live mode"), "{e}");
    assert!(e.contains("propose: true"), "{e}");
    // `propose` solo con `app`.
    let e = c.err("tlaku_open_document", json!({"propose": true})).await;
    assert!(e.contains("only applies with app"), "{e}");
}

#[tokio::test]
async fn the_wait_is_clamped_and_an_old_app_is_explained() {
    let (bridge, mut c, _dir) = live("pt", vec![tab("t1", "A")]).await;
    let doc = open_proposal(&mut c).await;
    for (asked, sent) in [(1, 5), (9999, 600), (45, 45)] {
        c.ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [rect(&format!("r{asked}"))]}),
        )
        .await;
        c.ok(
            "tlaku_propose_in_app",
            json!({"doc_id": doc, "wait_s": asked}),
        )
        .await;
        let s = bridge.state.lock().unwrap();
        assert_eq!(s.proposals.last().unwrap().timeout_s, sent);
    }
    // Una app anterior a las propuestas no conoce el método.
    bridge.state.lock().unwrap().no_propose = true;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("viejo")]}),
    )
    .await;
    let e = c.err("tlaku_propose_in_app", json!({"doc_id": doc})).await;
    assert!(e.contains("does not support proposals"), "{e}");
    assert!(e.contains("keeps your local edits"), "{e}");
}

#[tokio::test]
async fn a_connection_lost_while_waiting_says_the_outcome_is_unknown() {
    let (bridge, mut c, _dir) = live("pk", vec![tab("t1", "A")]).await;
    bridge.state.lock().unwrap().propose_mode = ProposeMode::Wait;
    let doc = open_proposal(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("a")]}),
    )
    .await;
    let (e, ()) = tokio::join!(
        c.err("tlaku_propose_in_app", json!({"doc_id": doc})),
        async {
            bridge.wait_for_proposal().await;
            bridge.kick_connections();
        }
    );
    assert!(e.contains("outcome is unknown"), "{e}");
    assert!(e.contains("still has your local edits"), "{e}");
    assert_eq!(object_ids(&mut c, &doc).await, ["a"]);
}

#[tokio::test]
async fn undo_in_proposal_mode_stays_local() {
    let (bridge, mut c, _dir) = live("pu", vec![tab("t1", "A")]).await;
    let doc = open_proposal(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("a")]}),
    )
    .await;
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert!(object_ids(&mut c, &doc).await.is_empty());
    assert!(bridge.state.lock().unwrap().applied.is_empty());
    assert_eq!(bridge.tab("t1").revision, 1);
}
