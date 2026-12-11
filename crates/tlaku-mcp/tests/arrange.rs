//! `tlaku_arrange`: acomodo con `tlaku-nest` (dentro de la hoja, sin solapes, simulacro, deshacer,
//! copias, grupos, hojas, conflictos y modo en vivo).

mod common;

use common::fake_bridge::{FakeBridge, tab};
use common::{Client, TempDir};
use serde_json::{Value, json};

type Box4 = [f64; 4];

fn rect(id: &str, w: f64, h: f64) -> Value {
    json!({"op": "add_shape", "id": id, "shape": "rect", "w_mm": w, "h_mm": h})
}

/// Cajas `[x0, y0, x1, y1]` de todos los objetos, por id.
async fn boxes(c: &mut Client, doc: &str) -> Vec<(String, Box4)> {
    let list = c
        .ok("tlaku_list_objects", json!({"doc_id": doc, "limit": 200}))
        .await;
    list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            let b = o["bbox_mm"].as_array().unwrap();
            let f = |i: usize| b[i].as_f64().unwrap();
            (
                o["id"].as_str().unwrap().to_string(),
                [f(0), f(1), f(2), f(3)],
            )
        })
        .collect()
}

fn overlap(a: &Box4, b: &Box4) -> bool {
    // Se solapan por dentro con más de 1 µm.
    a[0] < b[2] - 1e-6 && b[0] < a[2] - 1e-6 && a[1] < b[3] - 1e-6 && b[1] < a[3] - 1e-6
}

fn assert_inside(b: &Box4, w: f64, h: f64) {
    let eps = 1e-3;
    assert!(
        b[0] >= -eps && b[1] >= -eps && b[2] <= w + eps && b[3] <= h + eps,
        "fuera de la hoja {w}x{h}: {b:?}"
    );
}

/// Un documento de 200 x 200 con `n` rectángulos 30 x 20 todos encimados en el origen.
async fn stacked(c: &mut Client, n: usize) -> String {
    let d = c
        .ok("tlaku_open_document", json!({"bed_mm": [200, 200]}))
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let ops: Vec<Value> = (0..n).map(|i| rect(&format!("r{i}"), 30.0, 20.0)).collect();
    c.ok("tlaku_apply_ops", json!({"doc_id": d, "ops": ops}))
        .await;
    d
}

#[tokio::test]
async fn ten_rectangles_end_up_inside_the_sheet_without_overlapping() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c, 10).await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [120, 90], "spacing_mm": 2, "time_limit_s": 3, "label": "Agent: nest"}),
        )
        .await;
    assert_eq!(r["applied"], true, "{r}");
    assert_eq!(r["placed"], 10, "{r}");
    assert_eq!(r["unplaced"], 0);
    assert_eq!(r["unplaced_ids"], json!([]));
    assert_eq!(r["sheets_used"], 1);
    assert_eq!(r["revision"], 2);
    assert!(r["utilization_pct"].as_f64().unwrap() > 30.0, "{r}");
    assert_eq!(r["changed"].as_array().unwrap().len(), 10);
    assert_eq!(r["created"], json!([]));
    let bbox = r["bbox_mm"].as_array().unwrap();
    assert!(bbox[2].as_f64().unwrap() <= 120.001 && bbox[3].as_f64().unwrap() <= 90.001);

    let all = boxes(&mut c, &d).await;
    assert_eq!(all.len(), 10);
    for (_, b) in &all {
        assert_inside(b, 120.0, 90.0);
    }
    for (i, (ia, a)) in all.iter().enumerate() {
        for (ib, b) in &all[i + 1..] {
            assert!(!overlap(a, b), "{ia} y {ib} se solapan: {a:?} {b:?}");
        }
    }
    // Una sola entrada de historial.
    let u = c.ok("tlaku_undo", json!({"doc_id": d})).await;
    assert_eq!(u["undone"], "Agent: nest");
}

#[tokio::test]
async fn a_piece_bigger_than_the_sheet_goes_to_unplaced() {
    let mut c = Client::start(&[]).await;
    let d = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [rect("chica", 20.0, 10.0), rect("grande", 300.0, 10.0)]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [100, 100], "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["placed"], 1, "{r}");
    assert_eq!(r["unplaced"], 1);
    assert_eq!(r["unplaced_ids"], json!([{"id": "grande", "copy": 0}]));
    assert_eq!(r["applied"], true);
    assert!(
        r["warnings"][0].as_str().unwrap().contains("did not fit"),
        "{r}"
    );
    // La grande no se movió.
    let all = boxes(&mut c, &d).await;
    let g = all.iter().find(|(i, _)| i == "grande").unwrap().1;
    assert_eq!(g, [0.0, 0.0, 300.0, 10.0]);

    // Si nada cabe, no se cambia nada.
    let d2 = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d2, "ops": [rect("grande", 300.0, 10.0)]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d2, "sheet_mm": [100, 100], "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["applied"], false, "{r}");
    assert_eq!(r["placed"], 0);
    assert_eq!(r["revision"], 1);
}

#[tokio::test]
async fn dry_run_reports_but_does_not_change_the_document() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c, 4).await;
    let before = boxes(&mut c, &d).await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "dry_run": true, "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["dry_run"], true);
    assert_eq!(r["applied"], false);
    assert_eq!(r["placed"], 4);
    assert_eq!(r["revision"], 1);
    assert_eq!(boxes(&mut c, &d).await, before);
    let info = c.ok("tlaku_doc_info", json!({"doc_id": d})).await;
    assert_eq!(info["revision"], 1);
}

#[tokio::test]
async fn undo_restores_the_previous_positions() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c, 5).await;
    let before = boxes(&mut c, &d).await;
    c.ok("tlaku_arrange", json!({"doc_id": d, "time_limit_s": 2}))
        .await;
    assert_ne!(boxes(&mut c, &d).await, before);
    let u = c.ok("tlaku_undo", json!({"doc_id": d})).await;
    assert_eq!(u["undone"], "Agent: arrange");
    assert_eq!(boxes(&mut c, &d).await, before);
}

#[tokio::test]
async fn copies_create_new_objects_and_ids_pick_what_moves() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c, 2).await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ["r0"], "copies": 4, "sheet_mm": [200, 100], "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["pieces"], 1);
    assert_eq!(r["requested"], 4);
    assert_eq!(r["placed"], 4, "{r}");
    assert_eq!(r["changed"], json!(["r0"]));
    assert_eq!(r["created"].as_array().unwrap().len(), 3);
    let all = boxes(&mut c, &d).await;
    assert_eq!(all.len(), 5);
    // r1 no se tocó.
    assert_eq!(
        all.iter().find(|(i, _)| i == "r1").unwrap().1,
        [0.0, 0.0, 30.0, 20.0]
    );
    let mine: Vec<&Box4> = all
        .iter()
        .filter(|(i, _)| i != "r1")
        .map(|(_, b)| b)
        .collect();
    for b in &mine {
        assert_inside(b, 200.0, 100.0);
    }
    for (i, a) in mine.iter().enumerate() {
        for b in &mine[i + 1..] {
            assert!(!overlap(a, b));
        }
    }
}

#[tokio::test]
async fn extra_sheets_go_to_the_right() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c, 6).await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [60, 25], "max_sheets": 6, "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["placed"], 6, "{r}");
    assert!(r["sheets_used"].as_u64().unwrap() >= 3, "{r}");
    let sheets = r["sheets"].as_array().unwrap();
    assert_eq!(sheets[0]["bbox_mm"], json!([0.0, 0.0, 60.0, 25.0]));
    assert_eq!(sheets[1]["bbox_mm"], json!([80.0, 0.0, 140.0, 25.0]));
    for (_, b) in boxes(&mut c, &d).await {
        let inside = sheets.iter().any(|s| {
            let s = s["bbox_mm"].as_array().unwrap();
            let f = |i: usize| s[i].as_f64().unwrap();
            b[0] >= f(0) - 1e-3 && b[1] >= f(1) - 1e-3 && b[2] <= f(2) + 1e-3 && b[3] <= f(3) + 1e-3
        });
        assert!(inside, "{b:?} no está en ninguna hoja");
    }
}

#[tokio::test]
async fn a_group_moves_as_one_piece_and_keeps_its_shape() {
    let mut c = Client::start(&[]).await;
    let d = c
        .ok("tlaku_open_document", json!({"bed_mm": [300, 300]}))
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let part = c
        .ok(
            "tlaku_generate_part",
            json!({"doc_id": d, "generator": "box", "id": "caja",
                   "params": {"width_mm": 40, "depth_mm": 30, "height_mm": 20}}),
        )
        .await;
    let members: Vec<String> = part["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [rect("suelta", 25.0, 15.0)]}),
    )
    .await;
    let before = boxes(&mut c, &d).await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["pieces"], 2, "{r}");
    assert_eq!(r["placed"], 2);
    let after = boxes(&mut c, &d).await;
    // Sin giros, todos los miembros del grupo se movieron lo mismo.
    let shift = |id: &str| {
        let a = before.iter().find(|(i, _)| i == id).unwrap().1;
        let b = after.iter().find(|(i, _)| i == id).unwrap().1;
        [b[0] - a[0], b[1] - a[1]]
    };
    let first = shift(&members[0]);
    for m in &members {
        let s = shift(m);
        assert!(
            (s[0] - first[0]).abs() < 1e-3 && (s[1] - first[1]).abs() < 1e-3,
            "{m} se movió distinto del grupo: {s:?} vs {first:?}"
        );
    }
    // Las copias de un grupo van en un grupo nuevo.
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ["caja"], "copies": 2, "sheet_mm": [300, 300],
                   "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["placed"], 2, "{r}");
    assert_eq!(r["created"].as_array().unwrap().len(), members.len());
    let copy = r["created"][0].as_str().unwrap();
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": d, "id": copy}))
        .await;
    assert_eq!(o["object"]["group"], "caja_copy1", "{o}");
}

#[tokio::test]
async fn locked_objects_open_shapes_and_bad_arguments_are_explained() {
    let dir = TempDir::new("arr");
    let mut c = Client::start(&[dir.path()]).await;
    let d = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [
            rect("a", 10.0, 10.0),
            rect("b", 10.0, 10.0),
            {"op": "add_shape", "id": "abierta", "shape": "polygon", "points": [[0,0],[10,0],[10,10]], "closed": false}
        ]}),
    )
    .await;
    // Una forma abierta.
    let e = c.err("tlaku_arrange", json!({"doc_id": d})).await;
    assert!(e.contains("open shapes") && e.contains("abierta"), "{e}");
    let e = c
        .err("tlaku_arrange", json!({"doc_id": d, "ids": ["nada"]}))
        .await;
    assert!(e.contains("No object or group with id 'nada'"), "{e}");
    let e = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ["a"], "sheet_mm": [0, 10]}),
        )
        .await;
    assert!(e.contains("sheet_mm"), "{e}");
    let e = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ["a"], "copies": 0}),
        )
        .await;
    assert!(e.contains("copies"), "{e}");
    let e = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ["a"], "allow_rotation": "step", "rotation_step_deg": 500}),
        )
        .await;
    assert!(e.contains("rotation_step_deg"), "{e}");

    // Un objeto bloqueado se deja fuera y se avisa.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [{"op": "delete", "ids": ["abierta"]}]}),
    )
    .await;
    c.ok("tlaku_save_as", json!({"doc_id": d, "path": "l.tlaku"}))
        .await;
    let text = std::fs::read_to_string(dir.join("l.tlaku")).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["objects"][1]["locked"] = json!(true);
    std::fs::write(dir.join("l.tlaku"), v.to_string()).unwrap();
    let o = c
        .ok("tlaku_open_document", json!({"path": "l.tlaku"}))
        .await;
    let d2 = o["doc_id"].as_str().unwrap();
    let r = c
        .ok("tlaku_arrange", json!({"doc_id": d2, "time_limit_s": 1}))
        .await;
    assert_eq!(r["pieces"], 1, "{r}");
    assert_eq!(r["skipped"], json!([{"id": "b", "reason": "locked"}]));
}

#[tokio::test]
async fn a_stale_base_revision_is_a_conflict_and_changes_nothing() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c, 3).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [rect("x", 5.0, 5.0)]}),
    )
    .await;
    let before = boxes(&mut c, &d).await;
    let e = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "base_revision": 1, "time_limit_s": 1}),
        )
        .await;
    assert!(e.contains("Revision conflict"), "{e}");
    assert_eq!(boxes(&mut c, &d).await, before);
}

#[tokio::test]
async fn live_documents_get_the_arrangement_as_one_step_in_the_app() {
    let dir = TempDir::new("arrlive");
    let bridge = FakeBridge::start("arr", vec![tab("t1", "A")]).await;
    let mut c = Client::start_live(&[dir.path()], &bridge.discovery, 5_000).await;
    let r = c.ok("tlaku_open_document", json!({"app": true})).await;
    let d = r["doc_id"].as_str().unwrap().to_string();
    let ops: Vec<Value> = (0..4).map(|i| rect(&format!("p{i}"), 30.0, 20.0)).collect();
    c.ok("tlaku_apply_ops", json!({"doc_id": d, "ops": ops}))
        .await;
    assert_eq!(bridge.state.lock().unwrap().applied.len(), 1);

    // El simulacro no manda nada.
    c.ok(
        "tlaku_arrange",
        json!({"doc_id": d, "dry_run": true, "time_limit_s": 1}),
    )
    .await;
    assert_eq!(bridge.state.lock().unwrap().applied.len(), 1);

    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [100, 60], "label": "Agent: acomodo", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["applied"], true, "{r}");
    assert_eq!(r["placed"], 4);
    {
        let s = bridge.state.lock().unwrap();
        assert_eq!(s.applied.len(), 2, "un solo paso en la app");
        assert_eq!(s.applied[1].base_revision, 2);
        assert_eq!(s.applied[1].label, "acomodo");
    }
    assert_eq!(bridge.object_count("t1"), 4);
    assert_eq!(bridge.tab("t1").revision, 3);

    // Si el usuario cambió el diseño mientras tanto, la app lo rechaza y nada queda a medias.
    let mut doc = bridge.tab("t1").doc;
    doc["objects"] = json!([]);
    bridge.user_edit("t1", doc);
    let e = c
        .err("tlaku_arrange", json!({"doc_id": d, "time_limit_s": 1}))
        .await;
    assert!(e.to_lowercase().contains("changed"), "{e}");
}
