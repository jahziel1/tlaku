//! Ronda 7 (A): `tlaku_arrange` con una capa por hoja (aviso y `per_sheet: layer`), `flatten` con
//! objetos sin relleno (`unfilled`) y piezas vaciadas con nombre, vecinos separados por `morph` y
//! `fit_to` al importar un SVG.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn r(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!("M{x0} {y0} L{x1} {y0} L{x1} {y1} L{x0} {y1} Z ")
}

fn notes(r: &Value, i: usize) -> String {
    r["results"][i]["notes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .unwrap_or_default()
}

async fn bbox_of(c: &mut Client, doc: &str, id: &str) -> [f64; 4] {
    let l = c
        .ok("tlaku_list_objects", json!({"doc_id": doc, "limit": 200}))
        .await;
    let o = l["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == id)
        .unwrap_or_else(|| panic!("no hay {id}: {l}"))
        .clone();
    let b = o["bbox_mm"].as_array().unwrap();
    [0, 1, 2, 3].map(|i| b[i].as_f64().unwrap())
}

async fn area(c: &mut Client, doc: &str, id: &str) -> f64 {
    let r = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": [id], "estimate_time": false}),
        )
        .await;
    r["objects"][0]["area_mm2"].as_f64().unwrap_or(0.0)
}

fn near(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= 0.5, "{what}: {a} != {b}");
}

// ------------------------------------------------------------------ arrange: una capa por hoja

/// Tres capas apiladas de tamaño parecido, cada una en su capa de color y grupo.
async fn stacked(c: &mut Client) -> String {
    let d = c
        .ok("tlaku_open_document", json!({"bed_mm": [300, 300]}))
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let layers = [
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
            r(0.0, 0.0, 200.0, 20.0) + &r(30.0, 40.0, 90.0, 60.0),
        ),
    ];
    let mut ops: Vec<Value> = Vec::new();
    for (k, (name, path)) in layers.iter().enumerate() {
        ops.push(json!({"op": "add_shape", "id": name, "shape": "path", "d": path}));
        ops.push(json!({"op": "split", "ids": [name]}));
        ops.push(json!({"op": "set_layer", "ids": [name], "layer": format!("L{}", k + 1)}));
    }
    c.ok("tlaku_apply_ops", json!({"doc_id": d, "ops": ops}))
        .await;
    d
}

#[tokio::test]
async fn arrange_suggests_per_sheet_when_layers_end_up_together() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c).await;
    let rep = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "dry_run": true, "time_limit_s": 2}),
        )
        .await;
    let w = rep["warnings"].to_string();
    assert!(w.contains("per_sheet") && w.contains("layer"), "{w}");
    assert!(w.contains("L1") && w.contains("L2"), "{w}");

    // La descripción de la herramienta y del argumento lo dicen.
    let tools = c.list_tools().await;
    let t = tools
        .iter()
        .find(|t| t["name"] == "tlaku_arrange")
        .unwrap()
        .to_string();
    assert!(
        t.contains("STACKED LAYERS") && t.contains("One layer per sheet"),
        "{t}"
    );

    // Con `per_sheet` pedido, no hay aviso.
    let rep = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "per_sheet": "group", "dry_run": true}),
        )
        .await;
    assert_eq!(rep["warnings"], json!([]), "{rep}");
}

#[tokio::test]
async fn arrange_per_sheet_layer_gives_each_document_layer_a_sheet() {
    let mut c = Client::start(&[]).await;
    let d = stacked(&mut c).await;
    let before = bbox_of(&mut c, &d, "capa2_1").await;
    let rep = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "per_sheet": "layer", "allow_rotation": "none",
                   "sheet_mm": [300, 300]}),
        )
        .await;
    assert_eq!(rep["applied"], true, "{rep}");
    assert_eq!(rep["sheets_used"], 3, "{rep}");
    assert_eq!(rep["placed"], 3, "{rep}");
    assert_eq!(rep["sheets"][0]["placed"], 1, "{rep}");
    // Cada capa en su hoja (320 mm entre hojas) y todas con el mismo corrimiento.
    let after = bbox_of(&mut c, &d, "capa2_1").await;
    let c1 = bbox_of(&mut c, &d, "capa1_1").await;
    let c3 = bbox_of(&mut c, &d, "capa3_1").await;
    // La caja común ya está en la esquina (0, 0): el corrimiento es solo el de la hoja.
    near(c1[0], 0.0, "capa1 en la primera hoja");
    near(after[0] - before[0], 320.0, "capa2 una hoja a la derecha");
    near(c3[0], 640.0, "capa3 dos hojas a la derecha");
    // `copies` no aplica.
    let msg = c
        .err(
            "tlaku_arrange",
            json!({"doc_id": d, "per_sheet": "layer", "copies": 2}),
        )
        .await;
    assert!(msg.contains("copies"), "{msg}");
}

// ------------------------------------------------------------------ flatten

/// Estado grande con relleno y, encima, una «ciudad» dibujada sin relleno dentro de él.
const CITY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
<path id="Estado" style="fill:#cccccc;stroke:#000000;stroke-width:0.1" d="M0 0H100V40H0Z"/>
<path id="Ciudad" style="fill:none;stroke:#000000;stroke-width:0.1" d="M40 10H60V30H40Z"/>
</svg>"##;

async fn import_city(c: &mut Client) -> String {
    let d = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [
            {"op": "import_svg", "id": "m", "svg": CITY_SVG, "one_object_per_element": true}
        ]}),
    )
    .await;
    d
}

#[tokio::test]
async fn flatten_names_unfilled_outline_over_a_filled_object_and_cover_cuts() {
    let mut c = Client::start(&[]).await;
    let d = import_city(&mut c).await;
    let r1 = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [{"op": "flatten", "ids": ["m_1", "m_2"]}]}),
        )
        .await;
    let n = notes(&r1, 0);
    assert!(
        n.contains("m_2 (over m_1)") && n.contains("unfilled"),
        "{n}"
    );
    near(area(&mut c, &d, "m_1").await, 4000.0, "estado intacto");
    // Sin cambios no hay paso de deshacer: se repite sobre el mismo documento.
    let r2 = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [
                {"op": "flatten", "ids": ["m_1", "m_2"], "unfilled": "cover"}]}),
        )
        .await;
    let n = notes(&r2, 0);
    assert!(!n.contains("fill none"), "{n}");
    near(
        area(&mut c, &d, "m_1").await,
        4000.0 - 400.0,
        "estado con hueco",
    );
    near(area(&mut c, &d, "m_2").await, 400.0, "ciudad");
}

#[tokio::test]
async fn flatten_lists_every_emptied_object_with_what_was_left() {
    let mut c = Client::start(&[]).await;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="20mm" viewBox="0 0 60 20">
<path id="a" style="fill:#111111" d="M0 0H20V20H0Z"/>
<path id="b" style="fill:#222222" d="M5 5H15V15H5Z"/>
<path id="c" style="fill:#333333" d="M0 0H30V20H0Z"/>
<path id="d" style="fill:#444444" d="M30 0H60V20H30Z"/>
</svg>"##;
    let d = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [
            {"op": "import_svg", "id": "p", "svg": svg, "one_object_per_element": true}]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [{"op": "flatten", "ids": ["p_1", "p_2", "p_3", "p_4"]}]}),
        )
        .await;
    let n = notes(&r, 0);
    // a y b quedan debajo de c: se listan las dos con lo que les queda.
    assert!(n.contains("p_1 (0.00 of 400.0 mm2 left)"), "{n}");
    assert!(n.contains("p_2 (0.00 of 100.0 mm2 left)"), "{n}");
    assert!(n.contains("2 object(s)"), "{n}");
}

// ------------------------------------------------------------------ morph

#[tokio::test]
async fn morph_warns_when_neighbours_that_shared_an_edge_move_apart() {
    let mut c = Client::start(&[]).await;
    let d = c.open_empty().await;
    // A con una lengüeta de 3 mm de ancho que toca a B: la apertura de radio 2 la quita.
    let a_path = "M0 0 L20 0 L20 8.5 L30 8.5 L30 11.5 L20 11.5 L20 20 L0 20 Z";
    let b_path = r(30.0, 0.0, 50.0, 20.0);
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [
            {"op": "add_shape", "id": "A", "shape": "path", "d": a_path},
            {"op": "add_shape", "id": "B", "shape": "path", "d": b_path}]}),
    )
    .await;
    let rep = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [
                {"op": "morph", "ids": ["A", "B"], "kind": "open", "radius_mm": 2}]}),
        )
        .await;
    let n = notes(&rep, 0);
    assert!(
        n.contains("Neighbours moved apart") && n.contains("A/B"),
        "{n}"
    );

    // Piezas con un borde recto compartido: la apertura no las separa y no hay aviso.
    let d2 = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d2, "ops": [
            {"op": "add_shape", "id": "A", "shape": "path", "d": r(0.0, 0.0, 20.0, 20.0)},
            {"op": "add_shape", "id": "B", "shape": "path", "d": r(20.0, 0.0, 40.0, 20.0)}]}),
    )
    .await;
    let rep = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d2, "ops": [
                {"op": "morph", "ids": ["A", "B"], "kind": "open", "radius_mm": 1}]}),
        )
        .await;
    assert!(!notes(&rep, 0).contains("Neighbours"), "{}", notes(&rep, 0));
}

// ------------------------------------------------------------------ import: fit_to

/// Un «mar» enorme y la «tierra» que importa.
const SEA_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">
<path id="mar" style="fill:#aaccff" d="M0 0H200V100H0Z"/>
<path id="tierra" style="fill:#99aa66" d="M50 20H150V80H50Z"/>
</svg>"##;

#[tokio::test]
async fn import_svg_fit_to_sizes_by_the_content_not_the_sea() {
    let mut c = Client::start(&[]).await;
    let d = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [
            {"op": "import_svg", "id": "s", "svg": SEA_SVG, "width_mm": 50, "fit_to": ["tierra"]}]}),
    )
    .await;
    let land = bbox_of(&mut c, &d, "s_2").await;
    near(land[2] - land[0], 50.0, "tierra mide width_mm");
    let sea = bbox_of(&mut c, &d, "s_1").await;
    near(sea[2] - sea[0], 100.0, "el mar sigue la misma escala");
    // Sin fit_to es el comportamiento de siempre: el mar manda.
    let d2 = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d2, "ops": [
            {"op": "import_svg", "id": "s", "svg": SEA_SVG, "width_mm": 50,
             "one_object_per_element": true}]}),
    )
    .await;
    let sea = bbox_of(&mut c, &d2, "s_1").await;
    near(sea[2] - sea[0], 50.0, "mar escalado");
    let rep = c
        .call(
            "tlaku_apply_ops",
            json!({"doc_id": d2, "ops": [
                {"op": "import_svg", "id": "t", "svg": SEA_SVG, "fit_to": ["nada"]}]}),
        )
        .await;
    assert!(rep.text().contains("fit_to"), "{}", rep.text());
}

#[tokio::test]
async fn import_design_fit_to_sizes_by_the_content_not_the_sea() {
    let dir = TempDir::new("fit");
    std::fs::write(dir.join("s.svg"), SEA_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let d = c.open_empty().await;
    let out = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": d, "path": "s.svg", "width_mm": 50, "fit_to": ["tierra"],
                   "at": [10, 10]}),
        )
        .await;
    assert_eq!(out["scale"], 0.5, "{out}");
    let ids = out["created"].as_array().unwrap();
    assert_eq!(ids.len(), 2, "{out}");
    let land = bbox_of(&mut c, &d, ids[1].as_str().unwrap()).await;
    near(land[2] - land[0], 50.0, "tierra");
    near(land[0], 10.0, "la caja de la tierra va en at");
}

#[tokio::test]
async fn arrange_suggests_per_sheet_for_stacked_layers_of_different_size() {
    // Como el paisaje: el cielo es el marco entero y el primer plano, mucho más bajo, va dentro.
    let mut c = Client::start(&[]).await;
    let d = c
        .ok("tlaku_open_document", json!({"bed_mm": [300, 300]}))
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let ops = json!([
        {"op": "add_shape", "id": "sky", "shape": "path", "d": r(0.0, 0.0, 200.0, 150.0)},
        {"op": "set_layer", "ids": ["sky"], "layer": "Cielo"},
        {"op": "add_shape", "id": "fore", "shape": "path", "d": r(0.0, 0.0, 200.0, 70.0)},
        {"op": "set_layer", "ids": ["fore"], "layer": "Primer plano"},
    ]);
    c.ok("tlaku_apply_ops", json!({"doc_id": d, "ops": ops}))
        .await;
    let rep = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": d, "sheet_mm": [300, 300], "max_sheets": 2, "dry_run": true, "time_limit_s": 2}),
        )
        .await;
    assert_eq!(rep["sheets_used"], json!(1), "{rep}");
    let w = rep["warnings"].to_string();
    assert!(w.contains("per_sheet") && w.contains("Cielo"), "{w}");
}
