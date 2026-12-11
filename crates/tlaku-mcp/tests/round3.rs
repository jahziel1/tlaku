//! Ronda 3, etapa A: modo stencil de `levels`, `fill_holes`, nombres del SVG al importar,
//! `polar_array`, `sort`/`limit` de `tlaku_list_objects`, `min_size_mm` de `split`,
//! `mask_polygon_px` de la comparación y el aviso `island` por objeto.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};
use std::io::Cursor;

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

fn bbox(v: &Value) -> [f64; 4] {
    let a = v.as_array().unwrap();
    [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())
}

fn png_of(img: image::GrayImage) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// Círculos concéntricos de luminancia 20 / 110 / 190 sobre blanco (300 x 300 px).
fn rings() -> Vec<u8> {
    png_of(image::GrayImage::from_fn(300, 300, |x, y| {
        let d = (f64::from(x) - 150.0).hypot(f64::from(y) - 150.0);
        image::Luma([if d < 50.0 {
            20
        } else if d < 90.0 {
            110
        } else if d < 130.0 {
            190
        } else {
            255
        }])
    }))
}

async fn open_with(c: &mut Client, ops: Value) -> String {
    let doc = c.open_empty().await;
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    doc
}

async fn apply(c: &mut Client, doc: &str, ops: Value) -> Value {
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await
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

async fn area(c: &mut Client, doc: &str, id: &str) -> f64 {
    let r = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": [id], "estimate_time": false}),
        )
        .await;
    r["objects"][0]["area_mm2"].as_f64().unwrap_or(0.0)
}

fn issue<'a>(report: &'a Value, code: &str) -> Option<&'a Value> {
    report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["code"] == code)
}

// ------------------------------------------------------------------ 1. stencil

#[tokio::test]
async fn stencil_gives_each_band_as_sheet_minus_band_with_bridges() {
    let dir = TempDir::new("r3-stencil");
    std::fs::write(dir.join("r.png"), rings()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "r.png", "width_mm": 90, "at": [10, 10],
                   "levels": [0.33, 0.66], "id": "st", "preview": false,
                   "stencil": {"margin_mm": 5, "bridge_width_mm": 1.5, "min_strip_mm": 0.8}}),
        )
        .await;
    let bands = r["bands"].as_array().unwrap();
    assert_eq!(bands.len(), 2, "{r}");
    // Un objeto por banda (sin grupo) y sus ids.
    assert_eq!(r["created"], json!(["st_t1", "st_t2"]), "{r}");
    for b in bands {
        assert_eq!(b["objects"], 1, "{b}");
        assert!(b.get("group").is_none() || b["group"].is_null(), "{b}");
        // La caja de la banda es la hoja: 90 mm de forma + 5 mm de margen por lado.
        let bb = bbox(&b["bbox_mm"]);
        near(bb[2] - bb[0], 100.0, 0.5, "ancho de la hoja");
        near(bb[0], 5.0, 0.2, "x de la hoja");
    }
    // Banda 1 (el disco central de 50 mm de diámetro): hoja menos disco, sin islas -> sin puentes.
    let a1 = area(&mut c, &doc, "st_t1").await;
    let disc = std::f64::consts::PI * 25.0 * 25.0;
    near(
        a1,
        100.0 * 100.0 - disc,
        10_000.0 * 0.01,
        "área de la banda 1",
    );
    // Banda 2 (el anillo): el disco de dentro es una isla; los puentes la unen a la hoja.
    let warnings = r["warnings"].to_string();
    assert!(
        warnings.contains("Band 2") && warnings.contains("bridge"),
        "{r}"
    );
    let ring = std::f64::consts::PI * (45.0f64.powi(2) - 25.0f64.powi(2));
    let a2 = area(&mut c, &doc, "st_t2").await;
    // Material = hoja - anillo + 2 puentes de 1,5 mm de ancho x unos 20 mm (la corona).
    assert!(
        a2 > 100.0 * 100.0 - ring,
        "los puentes suman material: {a2}"
    );
    assert!(a2 < 100.0 * 100.0 - ring + 150.0, "{a2}");
    // La hoja unida a su isla ya no avisa de islas sueltas.
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let islands: Vec<&Value> = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "island" && i["objects"] == json!(["st_t2"]))
        .collect();
    assert!(islands.is_empty(), "{rep}");
    // Un solo paso de deshacer.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
}

#[tokio::test]
async fn stencil_without_bridges_leaves_the_island_and_needs_levels() {
    let dir = TempDir::new("r3-stencil2");
    std::fs::write(dir.join("r.png"), rings()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "r.png", "width_mm": 90, "levels": [0.33, 0.66],
               "id": "st", "preview": false, "stencil": {"bridge_width_mm": 0}}),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(
        rep["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["code"] == "island" && i["objects"] == json!(["st_t2"])),
        "{rep}"
    );
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "r.png", "width_mm": 90, "stencil": {}}),
        )
        .await;
    assert!(msg.contains("levels"), "{msg}");
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "r.png", "width_mm": 90, "levels": [0.5],
                   "stencil": {"margin_mm": 0}}),
        )
        .await;
    assert!(msg.contains("margin_mm"), "{msg}");
}

#[tokio::test]
async fn stencil_cleans_strips_thinner_than_min_strip() {
    // Dos óvalos separados por 0,3 mm de material: con min_strip 1 la tira desaparece.
    let dir = TempDir::new("r3-strip");
    let img = png_of(image::GrayImage::from_fn(200, 100, |x, _| {
        // Dos bloques negros con una franja blanca de 1 px (0,3 mm) entre ellos.
        image::Luma([if (10..99).contains(&x) || (100..190).contains(&x) {
            20
        } else {
            255
        }])
    }));
    std::fs::write(dir.join("s.png"), img).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "s.png", "width_mm": 60, "levels": [0.5],
                   "id": "t", "preview": false, "speckle_px": 1,
                   "stencil": {"bridge_width_mm": 0, "min_strip_mm": 1.0, "margin_mm": 4}}),
        )
        .await;
    assert!(r["warnings"].to_string().contains("thin strips"), "{r}");
}

// ------------------------------------------------------------------ 2. fill_holes

#[tokio::test]
async fn fill_holes_keeps_the_outer_silhouette() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            // Cuadrado de 40 con un hueco de 30, una isla de 10 dentro y un agujerito de 2 x 2.
            {"op": "add_shape", "id": "e", "shape": "path",
             "d": "M0 0H40V40H0Z M5 5H35V35H5Z M15 15H25V25H15Z"},
            {"op": "add_shape", "id": "f", "shape": "path",
             "d": "M0 0H40V40H0Z M5 5H25V25H5Z M30 30H32V32H30Z", "at": [60, 0]},
        ]),
    )
    .await;
    // Con max_area_mm2 solo se rellena el hueco chico (4 mm2), no el de 400.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "fill_holes", "ids": "f", "max_area_mm2": 10}]),
    )
    .await;
    assert!(notes(&r, 0).contains("filled 1 hole"), "{r}");
    near(area(&mut c, &doc, "f").await, 1600.0 - 400.0, 0.5, "f");
    // Sin límite: todos los huecos, y lo que hay dentro (la isla) se va con ellos.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "fill_holes", "ids": ["e", "f"]}]),
    )
    .await;
    assert!(notes(&r, 0).contains("filled 1 hole"), "{r}");
    near(area(&mut c, &doc, "e").await, 1600.0, 0.5, "e");
    near(area(&mut c, &doc, "f").await, 1600.0, 0.5, "f");
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "e"}))
        .await;
    assert_eq!(o["object"]["contours"], 1, "{o}");
    // Ya sin huecos: no cambia nada.
    let r = apply(&mut c, &doc, json!([{"op": "fill_holes", "ids": "e"}])).await;
    assert!(notes(&r, 0).contains("no holes"), "{r}");
}

#[tokio::test]
async fn fill_holes_warns_when_the_outline_is_open() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "a", "shape": "path",
                "d": "M0 0H40V40H0 M10 10H30V30H10Z"}]),
    )
    .await;
    let r = apply(&mut c, &doc, json!([{"op": "fill_holes", "ids": "a"}])).await;
    let n = notes(&r, 0);
    assert!(n.contains("open contour") && n.contains("close"), "{n}");
}

// ------------------------------------------------------------------ 3. nombres del SVG

const MAP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
  width="100mm" height="50mm" viewBox="0 0 100 50">
  <path id="MX-JAL" inkscape:label="Jalisco" d="M0 0H10V10H0Z" fill="#ff0000"/>
  <path id="MX-COL" d="M20 0H30V10H20Z" fill="#ff0000"><title>Colima</title></path>
  <path id="MX-NAY" d="M40 0H50V10H40Z" fill="#ff0000"/>
</svg>"##;

#[tokio::test]
async fn import_design_names_svg_elements_one_object_each() {
    let dir = TempDir::new("r3-svg");
    std::fs::write(dir.join("m.svg"), MAP_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Por omisión: un objeto por color y un aviso que explica cómo conservarlos.
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "m.svg"}),
        )
        .await;
    assert_eq!(r["created"].as_array().unwrap().len(), 1, "{r}");
    assert!(r.get("names").is_none() || r["names"].is_null(), "{r}");
    assert!(
        r["warnings"].to_string().contains("one_object_per_element"),
        "{r}"
    );
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    // Un objeto por elemento y el mapa id -> nombre.
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "m.svg", "one_object_per_element": true,
                   "id_prefix": "mx"}),
        )
        .await;
    assert_eq!(r["created"], json!(["mx_1", "mx_2", "mx_3"]), "{r}");
    assert_eq!(
        r["names"],
        json!({"mx_1": "Jalisco", "mx_2": "Colima", "mx_3": "MX-NAY"}),
        "{r}"
    );
    assert!(r.to_string().contains("Jalisco"));
    // Cada objeto es un cuadrado de 10 x 10.
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "mx_2"}))
        .await;
    let bb = bbox(&o["object"]["bbox_mm"]);
    near(bb[2] - bb[0], 10.0, 0.05, "ancho");
    near(bb[0], 20.0, 0.05, "x");
}

#[tokio::test]
async fn import_svg_op_reports_names_in_the_notes() {
    let dir = TempDir::new("r3-svgop");
    std::fs::write(dir.join("m.svg"), MAP_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "import_svg", "path": "m.svg", "id": "mx", "one_object_per_element": true}]),
    )
    .await;
    let n = notes(&r, 0);
    assert!(
        n.contains("mx_1=Jalisco") && n.contains("mx_2=Colima"),
        "{n}"
    );
    assert_eq!(r["created"].as_array().unwrap().len(), 3);
}

// ------------------------------------------------------------------ 4. polar_array

fn center_of(v: &Value) -> [f64; 2] {
    let b = bbox(v);
    [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
}

#[tokio::test]
async fn polar_array_makes_real_copies_around_a_center() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "p", "shape": "rect", "w_mm": 4, "h_mm": 2,
                "at": [28, -1]}]),
    )
    .await;
    // Falta el centro: la caja del documento es la del propio objeto.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "polar_array", "ids": "p", "count": 6}]}),
        )
        .await;
    assert!(msg.contains("center_mm"), "{msg}");
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "polar_array", "ids": "p", "count": 6, "center_mm": [0, 0]}]),
    )
    .await;
    // 5 copias nuevas (la original cuenta) en un grupo.
    assert_eq!(r["created"].as_array().unwrap().len(), 5, "{r}");
    assert!(notes(&r, 0).contains("group 'p_polar'"), "{r}");
    for (k, o) in r["objects"].as_array().unwrap().iter().enumerate() {
        let c2 = center_of(&o["bbox_mm"]);
        // Todas a 30 mm del centro, y la k-ésima a 60 * (k + 1) grados.
        near(c2[0].hypot(c2[1]), 30.0, 0.2, "radio");
        let ang = c2[1].atan2(c2[0]).to_degrees().rem_euclid(360.0);
        near(ang, 60.0 * (k as f64 + 1.0), 0.5, "ángulo");
    }
    // El grupo se mueve junto.
    apply(&mut c, &doc, json!([{"op": "delete", "ids": "p_polar"}])).await;
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 1);
}

#[tokio::test]
async fn polar_array_arc_and_orientation() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "p", "shape": "rect", "w_mm": 10, "h_mm": 2,
                "at": [20, -1]}]),
    )
    .await;
    // Medio círculo, 3 piezas (la original, una a 90 y la última a 180), sin girar las copias.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "polar_array", "ids": "p", "count": 3, "center_mm": [0, 0],
                "angle_deg": 180, "rotate_copies": false, "id": "arco"}]),
    )
    .await;
    let objs = r["objects"].as_array().unwrap();
    assert_eq!(objs.len(), 2, "{r}");
    let (a, b) = (
        center_of(&objs[0]["bbox_mm"]),
        center_of(&objs[1]["bbox_mm"]),
    );
    near(a[0], 0.0, 0.2, "x a 90");
    near(a[1], 25.0, 0.2, "y a 90");
    near(b[0], -25.0, 0.2, "x a 180");
    near(b[1], 0.0, 0.2, "y a 180");
    // Sin girar: siguen midiendo 10 x 2.
    let bb = bbox(&objs[0]["bbox_mm"]);
    near(bb[2] - bb[0], 10.0, 0.05, "ancho");
    near(bb[3] - bb[1], 2.0, 0.05, "alto");
    // Con giro, la de 90 grados queda vertical (2 x 10).
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "polar_array", "ids": "p", "count": 5, "center_mm": [0, 0], "angle_deg": 360,
                "id": "giro"}]),
    )
    .await;
    let first = &r["objects"][0]["bbox_mm"];
    let b1 = bbox(first);
    // k = 1 -> 72 grados: la caja ya no es la de 10 x 2.
    assert!((b1[3] - b1[1]) > 5.0, "{b1:?}");
    // Errores claros.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "polar_array", "ids": "p", "count": 1, "center_mm": [0, 0]}]}),
        )
        .await;
    assert!(msg.contains("count"), "{msg}");
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "polar_array", "ids": "p", "count": 3, "center_mm": [0, 0], "id": "arco"}]}),
        )
        .await;
    assert!(msg.contains("arco"), "{msg}");
}

// ------------------------------------------------------------------ 5. list_objects sort

#[tokio::test]
async fn list_objects_sorts_by_area_size_and_natural_id_with_limit() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "p_10", "shape": "rect", "w_mm": 5, "h_mm": 5},
            {"op": "add_shape", "id": "p_2", "shape": "rect", "w_mm": 30, "h_mm": 4, "at": [10, 0]},
            {"op": "add_shape", "id": "p_1", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [50, 0]},
        ]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_list_objects",
            json!({"doc_id": doc, "sort": "area", "limit": 2}),
        )
        .await;
    let ids: Vec<&str> = r["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap())
        .collect();
    // p_2 = 120 mm2, p_1 = 100 mm2, p_10 = 25 mm2.
    assert_eq!(ids, ["p_2", "p_1"], "{r}");
    assert_eq!(r["total"], 3);
    near(
        r["objects"][0]["area_mm2"].as_f64().unwrap(),
        120.0,
        0.01,
        "área",
    );
    assert_eq!(r["next_offset"], 2);
    let r = c
        .ok("tlaku_list_objects", json!({"doc_id": doc, "sort": "size"}))
        .await;
    assert_eq!(r["objects"][0]["id"], "p_2", "{r}");
    let r = c
        .ok("tlaku_list_objects", json!({"doc_id": doc, "sort": "id"}))
        .await;
    let ids: Vec<&str> = r["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["p_1", "p_2", "p_10"], "orden natural: {r}");
    // Sin sort: el orden del documento, y el área viene igual.
    let r = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert_eq!(r["objects"][0]["id"], "p_10");
    near(
        r["objects"][0]["area_mm2"].as_f64().unwrap(),
        25.0,
        0.01,
        "área",
    );
}

// ------------------------------------------------------------------ 6. split min_size_mm

#[tokio::test]
async fn split_drops_specks_below_min_size() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "m", "shape": "path",
                "d": "M0 0H10V10H0Z M20 0H30V10H20Z M40 0H40.5V0.5H40Z M50 0H50.4V0.4H50Z"}]),
    )
    .await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "split", "ids": "m", "min_size_mm": 1}]),
    )
    .await;
    let n = notes(&r, 0);
    assert!(
        n.contains("split into 2 pieces") && n.contains("dropped 2"),
        "{n}"
    );
    assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 2);
    // Si solo queda una pieza grande, el objeto sigue con su id.
    let doc2 = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "m", "shape": "path",
                "d": "M0 0H10V10H0Z M40 0H40.5V0.5H40Z"}]),
    )
    .await;
    let r = apply(
        &mut c,
        &doc2,
        json!([{"op": "split", "ids": "m", "min_size_mm": 1}]),
    )
    .await;
    assert!(notes(&r, 0).contains("one piece is left"), "{r}");
    assert_eq!(r["changed"], json!(["m"]), "{r}");
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc2, "ops": [{"op": "split", "ids": "m", "min_size_mm": -1}]}),
        )
        .await;
    assert!(msg.contains("min_size_mm"), "{msg}");
}

// ------------------------------------------------------------------ 7. máscara de la comparación

/// 200 x 100 px: dos cuadrados negros de 80 px a izquierda y derecha.
fn two_squares() -> Vec<u8> {
    png_of(image::GrayImage::from_fn(200, 100, |x, y| {
        let inside = (10..90).contains(&y) && ((10..90).contains(&x) || (110..190).contains(&x));
        image::Luma([if inside { 0 } else { 255 }])
    }))
}

#[tokio::test]
async fn compare_counts_only_inside_the_mask_polygon() {
    let dir = TempDir::new("r3-mask");
    std::fs::write(dir.join("ref.png"), two_squares()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    // El diseño solo tiene el cuadrado de la izquierda.
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "r", "shape": "rect", "w_mm": 40, "h_mm": 40, "at": [10, 10]}]),
    )
    .await;
    let whole = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png"}),
        )
        .await;
    assert!(whole["iou"].as_f64().unwrap() < 0.7, "{whole}");
    let part = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png",
                   "mask_polygon_px": [[0, 0], [100, 0], [100, 100], [0, 100]]}),
        )
        .await;
    assert!(part["iou"].as_f64().unwrap() > 0.95, "{part}");
    near(
        part["reference_mm2"].as_f64().unwrap(),
        1600.0,
        90.0,
        "referencia",
    );
    let msg = c
        .err(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png", "mask_polygon_px": [[0, 0], [10, 10]]}),
        )
        .await;
    assert!(msg.contains("mask_polygon_px"), "{msg}");
}

// ------------------------------------------------------------------ 8. island por objeto

#[tokio::test]
async fn island_warning_is_about_one_object_not_pieces_inside_a_frame() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            // Rompecabezas: un marco (con su hueco) y tres piezas, cada una un objeto aparte.
            {"op": "add_shape", "id": "marco", "shape": "path", "d": "M0 0H100V40H0Z M5 5H95V35H5Z"},
            {"op": "add_shape", "id": "pz1", "shape": "rect", "w_mm": 25, "h_mm": 25, "at": [8, 8]},
            {"op": "add_shape", "id": "pz2", "shape": "rect", "w_mm": 25, "h_mm": 25, "at": [38, 8]},
            {"op": "add_shape", "id": "pz3", "shape": "rect", "w_mm": 25, "h_mm": 25, "at": [68, 8]},
            // Una «O» de un solo objeto: su centro sí es una isla suelta.
            {"op": "add_shape", "id": "o", "shape": "path",
             "d": "M0 0H40V40H0Z M5 5H35V35H5Z M15 15H25V25H15Z", "at": [0, 60]},
        ]),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let islands: Vec<&Value> = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "island")
        .collect();
    assert_eq!(islands.len(), 1, "{rep}");
    assert_eq!(islands[0]["objects"], json!(["o"]));
    // En una capa de relleno (grabado) no avisa islas.
    c.ok(
        "tlaku_set_layer",
        json!({"doc_id": doc, "layer": 0, "mode": "fill"}),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(issue(&rep, "island").is_none(), "{rep}");
}
