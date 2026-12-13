//! Ronda 5 de `tlaku_arrange`: ninguna pieza queda fuera mientras sobran hojas (aunque se acabe el
//! tiempo de búsqueda) y `per_sheet: "group"` (una capa por hoja con el registro intacto).

mod common;

use common::Client;
use serde_json::{Value, json};

type Box4 = [f64; 4];

/// Un documento de 300 x 300 con una capa (grupo `name`) por cada trazado de `layers`. Cada
/// trazado son varios contornos cerrados (rectángulos con la sintaxis de un `path`), así que
/// `split` los deja como objetos `name_1`, `name_2`... del grupo `name`.
async fn layered(c: &mut Client, layers: &[(&str, &str)]) -> String {
    let d = c
        .ok("tlaku_open_document", json!({"bed_mm": [300, 300]}))
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut ops: Vec<Value> = Vec::new();
    for (name, path) in layers {
        ops.push(json!({"op": "add_shape", "id": name, "shape": "path", "d": path}));
        ops.push(json!({"op": "split", "ids": [name]}));
    }
    c.ok("tlaku_apply_ops", json!({"doc_id": d, "ops": ops}))
        .await;
    d
}

/// Rectángulo `[x0, y0, x1, y1]` como contorno de un `path`.
fn r(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!("M{x0} {y0} L{x1} {y0} L{x1} {y1} L{x0} {y1} Z ")
}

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// Tres capas apiladas en el mismo marco de 200 x 120 mm.
fn three_layers() -> Vec<(&'static str, String)> {
    vec![
        (
            "capa1",
            r(0.0, 0.0, 200.0, 20.0) + &r(0.0, 40.0, 100.0, 60.0),
        ),
        (
            "capa2",
            r(10.0, 10.0, 60.0, 50.0) + &r(120.0, 30.0, 190.0, 70.0),
        ),
        (
            "capa3",
            r(0.0, 100.0, 200.0, 120.0) + &r(30.0, 80.0, 90.0, 95.0),
        ),
    ]
}

async fn three(c: &mut Client) -> String {
    let layers = three_layers();
    let refs: Vec<(&str, &str)> = layers.iter().map(|(n, p)| (*n, p.as_str())).collect();
    layered(c, &refs).await
}

#[tokio::test]
async fn per_sheet_group_gives_each_layer_a_sheet_and_keeps_the_registration() {
    let mut c = Client::start(&[]).await;
    let d = three(&mut c).await;
    let before = boxes(&mut c, &d).await;
    assert_eq!(before.len(), 6, "{before:?}");
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ["capa1", "capa2", "capa3"], "sheet_mm": [300, 300],
                   "margin_mm": 5, "per_sheet": "group", "allow_rotation": "none"}),
        )
        .await;
    assert_eq!(r["applied"], true, "{r}");
    assert_eq!(r["pieces"], 3, "{r}");
    assert_eq!(r["placed"], 3);
    assert_eq!(r["unplaced"], 0);
    assert_eq!(r["sheets_used"], 3);
    assert_eq!(r["created"], json!([]));
    assert_eq!(r["sheets"][1]["bbox_mm"], json!([320.0, 0.0, 620.0, 300.0]));

    // Todas las capas se movieron lo mismo (el marco común va a la esquina (5, 5)); solo cambia la
    // hoja: la capa k a k * 320 mm a la derecha.
    let after = boxes(&mut c, &d).await;
    for (id, b0) in &before {
        let k = id[4..5].parse::<usize>().unwrap() - 1;
        let b1 = after.iter().find(|(i, _)| i == id).unwrap().1;
        assert!(near(b1[0] - b0[0], 5.0 + k as f64 * 320.0), "{id}: {b1:?}");
        assert!(near(b1[1] - b0[1], 5.0), "{id}: {b1:?}");
        // Sin giro: el tamaño no cambia.
        assert!(near(b1[2] - b1[0], b0[2] - b0[0]) && near(b1[3] - b1[1], b0[3] - b0[1]));
    }

    // check_design entiende las hojas (nada fuera de la cama) y un paso de deshacer lo devuelve todo.
    let rep = c.ok("tlaku_check_design", json!({"doc_id": d})).await;
    let outside = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "outside_bed")
        .count();
    assert_eq!(outside, 0, "{rep}");
    let u = c.ok("tlaku_undo", json!({"doc_id": d})).await;
    assert_eq!(u["undone"], "Agent: arrange");
    assert_eq!(boxes(&mut c, &d).await, before);
}

#[tokio::test]
async fn per_sheet_group_rotates_every_layer_the_same_when_it_only_fits_turned() {
    let mut c = Client::start(&[]).await;
    // La primera pieza de cada capa es la misma, para comparar su sitio en la hoja.
    let common_piece = r(0.0, 0.0, 200.0, 20.0);
    let layers = [
        ("capa1", common_piece.clone() + &r(0.0, 40.0, 100.0, 60.0)),
        ("capa2", common_piece.clone() + &r(120.0, 30.0, 190.0, 70.0)),
        ("capa3", common_piece + &r(0.0, 100.0, 200.0, 120.0)),
    ];
    let refs: Vec<(&str, &str)> = layers.iter().map(|(n, p)| (*n, p.as_str())).collect();
    let d = layered(&mut c, &refs).await;
    // Hoja de 130 x 300 con margen 5: el marco de 200 x 120 solo cabe de lado (120 x 200).
    let arrange =
        json!({"doc_id": d, "sheet_mm": [130, 300], "margin_mm": 5, "per_sheet": "group"});
    let mut quarter = arrange.clone();
    quarter["allow_rotation"] = json!("quarter");
    let rep = c.ok("tlaku_arrange", quarter).await;
    assert_eq!(rep["placed"], 3, "{rep}");
    let after = boxes(&mut c, &d).await;
    let step = 130.0 + 20.0;
    let mut first_boxes = Vec::new();
    for k in 0..3 {
        let id = format!("capa{}_1", k + 1);
        let b = after.iter().find(|(i, _)| *i == id).unwrap().1;
        // De 200 x 20 pasó a 20 x 200, y dentro de su hoja siempre en el mismo sitio.
        assert!(
            near(b[2] - b[0], 20.0) && near(b[3] - b[1], 200.0),
            "{id}: {b:?}"
        );
        first_boxes.push([b[0] - k as f64 * step, b[1], b[2] - k as f64 * step, b[3]]);
    }
    for b in &first_boxes[1..] {
        for i in 0..4 {
            assert!(near(b[i], first_boxes[0][i]), "{first_boxes:?}");
        }
    }
    // Todo el conjunto está dentro de la hoja con su margen.
    for (id, b) in &after {
        let k = (b[0] / step).floor();
        let (x0, x1) = (b[0] - k * step, b[2] - k * step);
        assert!(x0 >= 5.0 - 1e-3 && x1 <= 125.0 + 1e-3, "{id}: {b:?}");
        assert!(b[1] >= 5.0 - 1e-3 && b[3] <= 295.0 + 1e-3, "{id}: {b:?}");
    }

    // Con `none` el mismo marco no cabe: error claro y el documento no cambia.
    c.ok("tlaku_undo", json!({"doc_id": d})).await;
    let mut none = arrange;
    none["allow_rotation"] = json!("none");
    let msg = c.err("tlaku_arrange", none).await;
    assert!(msg.contains("do not fit a 130 x 300"), "{msg}");
    assert!(msg.contains("200 x 120"), "{msg}");
}

#[tokio::test]
async fn per_sheet_group_explains_bad_combinations() {
    let mut c = Client::start(&[]).await;
    let d = three(&mut c).await;
    let before = boxes(&mut c, &d).await;
    let msg = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "per_sheet": "group", "copies": 2}),
        )
        .await;
    assert!(msg.contains("copies"), "{msg}");
    let msg = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "per_sheet": "group", "max_sheets": 2}),
        )
        .await;
    assert!(msg.contains("needs 3 sheets"), "{msg}");
    assert_eq!(boxes(&mut c, &d).await, before, "no debe cambiar nada");
    // `nest` es el comportamiento de siempre.
    let ok = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "per_sheet": "nest", "time_limit_s": 2, "dry_run": true}),
        )
        .await;
    assert_eq!(ok["pieces"], 3, "{ok}");
}

/// Una capa: `n` contornos de 60 x 10 mm separados 12 mm hacia arriba, con muchos nodos cada uno.
fn busy_layer(n: usize) -> String {
    let mut d = String::new();
    for i in 0..n {
        let y = i as f64 * 12.0;
        // Un contorno "redondeado" a mano: 100 vértices en una elipse de 60 x 10.
        for k in 0..100 {
            let a = k as f64 / 100.0 * std::f64::consts::TAU;
            let (x, yy) = (30.0 + 30.0 * a.cos(), y + 5.0 + 5.0 * a.sin());
            d.push_str(&format!(
                "{}{x:.3} {yy:.3} ",
                if k == 0 { "M" } else { "L" }
            ));
        }
        d.push_str("Z ");
    }
    d
}

#[tokio::test]
async fn a_piece_that_fits_an_empty_sheet_is_not_left_out_when_sheets_remain() {
    let mut c = Client::start(&[]).await;
    // Cinco capas pesadas (varios contornos con muchos nodos), cada una tan grande que llena una
    // hoja: hacen falta cinco hojas y la búsqueda de cada una gasta su tiempo. Antes del arreglo la
    // última se quedaba fuera («did not fit») aunque cupiera sola y max_sheets lo permitía.
    let layers: Vec<(String, String)> = (1..=5)
        .map(|i| (format!("capa{i}"), busy_layer(10)))
        .collect();
    let refs: Vec<(&str, &str)> = layers
        .iter()
        .map(|(n, p)| (n.as_str(), p.as_str()))
        .collect();
    let d = layered(&mut c, &refs).await;
    let ids: Vec<String> = layers.iter().map(|(n, _)| n.clone()).collect();
    let rep = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "ids": ids, "sheet_mm": [80, 130], "margin_mm": 5,
                   "spacing_mm": 5, "max_sheets": 5, "allow_rotation": "quarter",
                   "time_limit_s": 1}),
        )
        .await;
    assert_eq!(rep["pieces"], 5, "{rep}");
    assert_eq!(rep["unplaced"], 0, "{rep}");
    assert_eq!(rep["placed"], 5, "{rep}");
    assert_eq!(rep["sheets_used"], 5, "{rep}");
    assert_eq!(rep["warnings"], json!([]), "{rep}");
}
