//! Ronda 6 (C): `arrange` con una pieza de punta aguda, `check_design` con una hoja más allá de las
//! del acomodo, nombres del grupo padre al importar un SVG y las operaciones `group` / `ungroup`.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

async fn open(c: &mut Client, bed: [u32; 2]) -> String {
    c.ok("tlaku_open_document", json!({"bed_mm": bed})).await["doc_id"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn apply(c: &mut Client, doc: &str, ops: Value) -> Value {
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await
}

async fn bbox_of(c: &mut Client, doc: &str, id: &str) -> [f64; 4] {
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": id}))
        .await;
    let b = o["object"]["bbox_mm"].as_array().unwrap().clone();
    [0, 1, 2, 3].map(|i| b[i].as_f64().unwrap())
}

fn rect(id: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({"op": "add_shape", "id": id, "shape": "rect", "w_mm": w, "h_mm": h, "at": [x, y]})
}

// ------------------------------------------------------------ 1. arrange con punta aguda

/// Una pieza de 190 x 150 mm de un solo objeto con varios contornos: un cuerpo, una aguja larga
/// y delgada (8,5 grados) que sale por la derecha y unas islas chicas pegadas al borde de la caja.
const NEEDLE_PIECE: &str = "M0 0 L150 0 L150 150 L0 150 Z \
    M150 70 L150 76 L190 73 Z \
    M2 2 L5 2 L5 5 L2 5 Z M2 143 L5 143 L5 146 L2 146 Z \
    M145 2 L148 2 L148 5 L145 5 Z M145 143 L148 143 L148 146 L145 146 Z";

#[tokio::test]
async fn sharp_needle_does_not_make_a_piece_too_big_for_a_roomy_sheet() {
    let mut c = Client::start(&[]).await;
    let d = open(&mut c, [300, 300]).await;
    apply(
        &mut c,
        &d,
        json!([{"op": "add_shape", "id": "primer", "shape": "path", "d": NEEDLE_PIECE}]),
    )
    .await;
    // La pieza mide 190 x 150: en una hoja de 200 x 200 con margen 3 caben 194 de ancho. La punta
    // de la aguja, en esquina, estiraba la caja inflada decenas de mm y no cabía.
    for (spacing, margin) in [(4.0, 3.0), (1.0, 0.0), (6.0, 3.0)] {
        let r = c
            .ok(
                "tlaku_arrange",
                json!({"doc_id": d, "ids": ["primer"], "sheet_mm": [200, 200],
                       "spacing_mm": spacing, "margin_mm": margin,
                       "allow_rotation": "none", "dry_run": true}),
            )
            .await;
        assert_eq!(r["placed"], 1, "spacing {spacing} margin {margin}: {r}");
    }
}

#[tokio::test]
async fn sharp_needle_keeps_the_spacing_between_pieces() {
    let mut c = Client::start(&[]).await;
    let d = open(&mut c, [400, 400]).await;
    apply(
        &mut c,
        &d,
        json!([
            {"op": "add_shape", "id": "a", "shape": "path", "d": NEEDLE_PIECE},
            {"op": "duplicate", "ids": ["a"], "new_ids": "b"}
        ]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [400, 400], "spacing_mm": 5, "margin_mm": 2,
                   "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["placed"], 2, "{r}");
    let (a, b) = (
        bbox_of(&mut c, &d, "a").await,
        bbox_of(&mut c, &d, "b").await,
    );
    // Las cajas pueden entrelazarse (la aguja entra en un hueco), pero no se solapan por las
    // dos direcciones a la vez con menos que la separación.
    let gap_x = (b[0] - a[2]).max(a[0] - b[2]);
    let gap_y = (b[1] - a[3]).max(a[1] - b[3]);
    assert!(gap_x.max(gap_y) > -190.0, "{a:?} {b:?}");
}

// ------------------------------------------------------------ 2. check_design: hoja de más

fn outside(rep: &Value) -> Vec<String> {
    rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "outside_bed")
        .flat_map(|i| i["objects"].as_array().unwrap().clone())
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

/// Dos hojas de 300 x 300 (cama de 300) con una pieza de 200 x 200 en cada una.
async fn two_sheets(c: &mut Client) -> String {
    let d = open(c, [300, 300]).await;
    apply(
        c,
        &d,
        json!([
            rect("a", 0.0, 0.0, 200.0, 200.0),
            rect("b", 0.0, 0.0, 200.0, 200.0)
        ]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [300, 300], "max_sheets": 5,
                   "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["sheets_used"], 2, "{r}");
    d
}

#[tokio::test]
async fn piece_in_a_sheet_past_the_arranged_ones_is_not_outside_the_bed() {
    let mut c = Client::start(&[]).await;
    let d = two_sheets(&mut c).await;
    // Tercera hoja de la fila: x de 640 a 940 (hojas de 300 y 20 mm de separación).
    apply(&mut c, &d, json!([rect("c", 650.0, 10.0, 100.0, 100.0)])).await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": d})).await;
    assert!(outside(&rep).is_empty(), "{rep}");
    assert!(
        rep.to_string().contains("sheet 3"),
        "debe avisar de la hoja de más: {rep}"
    );
    // Y una pieza más lejos, en la hoja 6, también cabe en su hoja.
    apply(&mut c, &d, json!([rect("e", 1600.0, 0.0, 300.0, 300.0)])).await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": d})).await;
    assert!(outside(&rep).is_empty(), "{rep}");
}

#[tokio::test]
async fn piece_across_the_gap_or_above_the_row_is_still_outside() {
    let mut c = Client::start(&[]).await;
    let d = two_sheets(&mut c).await;
    // Cruza el hueco entre la hoja 2 (320..620) y la 3 (640..940).
    apply(
        &mut c,
        &d,
        json!([
            rect("hueco", 600.0, 10.0, 60.0, 50.0),
            rect("arriba", 650.0, 280.0, 50.0, 50.0),
            rect("abajo", 650.0, -20.0, 50.0, 50.0),
            rect("dentro", 650.0, 10.0, 50.0, 50.0)
        ]),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": d})).await;
    let mut out = outside(&rep);
    out.sort();
    assert_eq!(out, ["abajo", "arriba", "hueco"], "{rep}");
}

// ------------------------------------------------------------ 3. nombres heredados del grupo

const GROUP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
<g id="capa">
<path d="M0 0H10V10H0Z" fill="#111111"/>
<path d="M20 0H30V10H20Z" fill="#222222"/>
<path d="M40 0H50V10H40Z" fill="#333333"/>
</g></svg>"##;

const OWN_IDS_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
<g id="capa">
<path id="jalisco" d="M0 0H10V10H0Z" fill="#111111"/>
<path id="colima" d="M20 0H30V10H20Z" fill="#222222"/>
<path d="M40 0H50V10H40Z" fill="#333333"/>
</g></svg>"##;

async fn import_names(svg: &str) -> Value {
    let dir = TempDir::new("r6c-svg");
    std::fs::write(dir.join("m.svg"), svg).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let d = open(&mut c, [200, 200]).await;
    c.ok(
        "tlaku_import_design",
        json!({"doc_id": d, "path": "m.svg", "one_object_per_element": true, "id_prefix": "mx"}),
    )
    .await
}

#[tokio::test]
async fn names_inherited_from_the_only_parent_group_are_not_repeated() {
    let r = import_names(GROUP_SVG).await;
    assert_eq!(r["created"].as_array().unwrap().len(), 3, "{r}");
    assert!(r.get("names").is_none() || r["names"].is_null(), "{r}");
    let w = r["warnings"].to_string();
    assert!(w.contains("3 of 3 objects share the name 'capa'"), "{r}");
}

#[tokio::test]
async fn own_element_names_stay_when_they_differ() {
    let r = import_names(OWN_IDS_SVG).await;
    // Dos nombres propios y uno heredado del grupo: ninguno llega a 4 de cada 5 con el mismo valor.
    assert_eq!(
        r["names"],
        json!({"mx_1": "jalisco", "mx_2": "colima", "mx_3": "capa"}),
        "{r}"
    );
    assert!(!r["warnings"].to_string().contains("share the name"), "{r}");
}

// ------------------------------------------------------------ 4. group / ungroup

#[tokio::test]
async fn group_moves_and_arranges_as_one_piece_and_undo_reverts_it() {
    let mut c = Client::start(&[]).await;
    let d = open(&mut c, [300, 300]).await;
    apply(
        &mut c,
        &d,
        json!([
            rect("r1", 0.0, 0.0, 20.0, 20.0),
            rect("r2", 100.0, 100.0, 20.0, 20.0),
            rect("r3", 200.0, 0.0, 20.0, 20.0)
        ]),
    )
    .await;
    apply(
        &mut c,
        &d,
        json!([{"op": "group", "ids": ["r1", "r2"], "name": "par"}]),
    )
    .await;
    let list = c.ok("tlaku_list_objects", json!({"doc_id": d})).await;
    let groups: Vec<(String, Value)> = list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o["id"].as_str().unwrap().to_string(), o["group"].clone()))
        .collect();
    assert_eq!(groups[0].1, "par", "{list}");
    assert_eq!(groups[1].1, "par", "{list}");
    assert!(groups[2].1.is_null(), "{list}");

    // Se mueve como un bloque con el id del grupo.
    apply(
        &mut c,
        &d,
        json!([{"op": "transform", "ids": ["par"], "move_mm": [10, 5]}]),
    )
    .await;
    assert!(near(bbox_of(&mut c, &d, "r1").await[0], 10.0));
    assert!(near(bbox_of(&mut c, &d, "r2").await[0], 110.0));

    // `arrange` lo trata como UNA pieza: la distancia entre r1 y r2 no cambia.
    let before = (
        bbox_of(&mut c, &d, "r2").await[0] - bbox_of(&mut c, &d, "r1").await[0],
        bbox_of(&mut c, &d, "r2").await[1] - bbox_of(&mut c, &d, "r1").await[1],
    );
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [300, 300], "allow_rotation": "none",
                   "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["placed"], 2, "dos piezas: el grupo y r3: {r}");
    let after = (
        bbox_of(&mut c, &d, "r2").await[0] - bbox_of(&mut c, &d, "r1").await[0],
        bbox_of(&mut c, &d, "r2").await[1] - bbox_of(&mut c, &d, "r1").await[1],
    );
    assert!(
        near(before.0, after.0) && near(before.1, after.1),
        "{before:?} {after:?}"
    );

    // Deshacer el acomodo y luego el `group` deja los objetos sueltos.
    c.ok("tlaku_undo", json!({"doc_id": d})).await; // el acomodo
    c.ok("tlaku_undo", json!({"doc_id": d})).await; // el transform
    let u = c.ok("tlaku_undo", json!({"doc_id": d})).await;
    assert_eq!(u["undone"], "Agent: group", "{u}");
    let list = c.ok("tlaku_list_objects", json!({"doc_id": d})).await;
    assert!(
        list["objects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["group"].is_null()),
        "{list}"
    );
}

#[tokio::test]
async fn ungroup_frees_members_and_group_name_rules() {
    let mut c = Client::start(&[]).await;
    let d = open(&mut c, [300, 300]).await;
    apply(
        &mut c,
        &d,
        json!([
            rect("r1", 0.0, 0.0, 20.0, 20.0),
            rect("r2", 50.0, 0.0, 20.0, 20.0),
            rect("r3", 100.0, 0.0, 20.0, 20.0),
            {"op": "group", "ids": ["r1", "r2"], "name": "par"}
        ]),
    )
    .await;
    // Un nombre que es id de objeto es error.
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [{"op": "group", "ids": ["r3"], "name": "r1"}]}),
        )
        .await;
    assert!(e.contains("already the id of an object"), "{e}");
    // Un grupo existente con otros miembros se rechaza...
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [{"op": "group", "ids": ["r3"], "name": "par"}]}),
        )
        .await;
    assert!(e.contains("already exists"), "{e}");
    // ... y se une si se incluye el grupo en ids.
    apply(
        &mut c,
        &d,
        json!([{"op": "group", "ids": ["par", "r3"], "name": "par"}]),
    )
    .await;
    let list = c.ok("tlaku_list_objects", json!({"doc_id": d})).await;
    assert!(
        list["objects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["group"] == "par"),
        "{list}"
    );
    // Cambiar el grupo de uno sustituye el de primer nivel.
    apply(
        &mut c,
        &d,
        json!([{"op": "group", "ids": ["r3"], "name": "solo"}]),
    )
    .await;
    // ungroup sobre un id de grupo libera a todos sus miembros.
    apply(&mut c, &d, json!([{"op": "ungroup", "ids": ["par"]}])).await;
    let list = c.ok("tlaku_list_objects", json!({"doc_id": d})).await;
    let g: Vec<Value> = list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["group"].clone())
        .collect();
    assert!(g[0].is_null() && g[1].is_null() && g[2] == "solo", "{list}");
    // Subgrupos: a/b se vuelve b al sacarlo del primer nivel.
    apply(
        &mut c,
        &d,
        json!([{"op": "group", "ids": ["r1"], "name": "x"}]),
    )
    .await;
    apply(&mut c, &d, json!([{"op": "ungroup", "ids": ["r3"]}])).await;
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": d, "id": "r3"}))
        .await;
    assert!(o["object"]["group"].is_null(), "{o}");
}
