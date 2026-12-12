//! M3a: `tlaku_inspect_image`, `tlaku_compare_with_reference` y el ancho mínimo real de
//! `tlaku_check_design` (cuellos angostos).

mod common;

use common::{Client, TempDir, circle_png};
use serde_json::{Value, json};

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

/// PNG de 200 x 100 px, blanco con un rectángulo negro de 160 x 80 px (dejando 10 % de margen).
fn rect_png() -> Vec<u8> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
    let mut pixmap = Pixmap::new(200, 100).unwrap();
    pixmap.fill(Color::WHITE);
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    paint.anti_alias = false;
    let path = PathBuilder::from_rect(Rect::from_xywh(20.0, 10.0, 160.0, 80.0).unwrap());
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    pixmap.encode_png().unwrap()
}

async fn doc_with(c: &mut Client, ops: Value) -> String {
    let doc = c.open_empty().await;
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    doc
}

fn issue<'a>(report: &'a Value, code: &str, obj: &str) -> Option<&'a Value> {
    report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["code"] == code && i["objects"].as_array().unwrap().iter().any(|o| o == obj))
}

// ------------------------------------------------------------------ ancho mínimo real

#[tokio::test]
async fn narrow_neck_is_found_in_a_bone_and_not_in_a_wide_rectangle() {
    let dir = TempDir::new("m3-neck");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = doc_with(
        &mut c,
        json!([
            // Hueso: dos extremos de 20 x 20 unidos por un cuello de 2 mm de alto.
            {"op": "add_shape", "id": "hueso", "shape": "polygon", "at": [10, 10], "points": [
                [0, 0], [20, 0], [20, 9], [60, 9], [60, 0], [80, 0], [80, 20], [60, 20],
                [60, 11], [20, 11], [20, 20], [0, 20]]},
            {"op": "add_shape", "id": "ancho", "shape": "rect", "w_mm": 60, "h_mm": 40, "at": [10, 60]}
        ]),
    )
    .await;
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "min_width_mm": 4}),
        )
        .await;
    let neck = issue(&rep, "narrow_neck", "hueso").unwrap_or_else(|| panic!("{rep}"));
    let at = neck["location_mm"].as_array().unwrap();
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    // El cuello va de x = 30 a 70 y está a la altura y = 20.
    assert!((30.0..=70.0).contains(&x), "x {x}");
    near(y, 20.0, 1.5, "y del cuello");
    assert!(
        neck["message"]
            .as_str()
            .unwrap()
            .contains("narrower than 4 mm"),
        "{neck}"
    );
    assert!(issue(&rep, "narrow_neck", "ancho").is_none(), "{rep}");

    // Con un mínimo de 1 mm el cuello de 2 mm ya es suficiente.
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "min_width_mm": 1}),
        )
        .await;
    assert!(issue(&rep, "narrow_neck", "hueso").is_none(), "{rep}");

    // Sin grosor, kerf ni mínimo no hay medición y la respuesta lo dice.
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(issue(&rep, "narrow_neck", "hueso").is_none());
    assert!(
        rep["limitations"].to_string().contains("narrow-neck check"),
        "{rep}"
    );

    // El grosor del material es el mínimo por omisión.
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "material_thickness_mm": 4}),
        )
        .await;
    assert!(issue(&rep, "narrow_neck", "hueso").is_some(), "{rep}");
}

#[tokio::test]
async fn narrow_diagonal_strip_is_found_even_though_its_box_is_big() {
    let dir = TempDir::new("m3-diag");
    let mut c = Client::start(&[dir.path()]).await;
    // Tira de 1,5 mm de ancho en diagonal: su caja mide unos 50 x 50.
    let doc = doc_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "tira", "shape": "polygon", "at": [10, 10],
             "points": [[0, 0], [1.06, 0], [50, 48.94], [50, 50], [48.94, 50], [0, 1.06]]}
        ]),
    )
    .await;
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "min_width_mm": 3}),
        )
        .await;
    assert!(issue(&rep, "narrow_neck", "tira").is_some(), "{rep}");
}

// ------------------------------------------------------------------ inspeccionar

#[tokio::test]
async fn inspect_image_classifies_a_silhouette_with_a_stable_threshold() {
    let dir = TempDir::new("m3-inspect");
    std::fs::write(dir.join("c.png"), circle_png(300, 110.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let r = c
        .call("tlaku_inspect_image", json!({"path": "c.png"}))
        .await;
    assert!(!r.is_error(), "{}", r.text());
    assert_eq!(r.content_types(), ["text"]);
    let out = r.structured().clone();
    assert_eq!(out["width_px"], 300);
    assert_eq!(out["classification"]["kind"], "silhouette", "{out}");
    near(
        out["suggested_trace"]["threshold"].as_f64().unwrap(),
        0.5,
        0.1,
        "umbral",
    );
    assert_eq!(out["suggested_trace"]["invert"], false, "{out}");
    assert_eq!(out["shapes"], 1);
    assert!(out["approx_colors"].as_u64().unwrap() <= 4, "{out}");
    assert_eq!(out["has_alpha"], false);
    // Sin tamaño real conocido avisa que hay que preguntarlo.
    assert!(out["warnings"].to_string().contains("real size"), "{out}");
    // Estable: la misma imagen da el mismo umbral.
    let again = c.ok("tlaku_inspect_image", json!({"path": "c.png"})).await;
    assert_eq!(again["suggested_trace"], out["suggested_trace"]);
    // La miniatura solo si se pide.
    let r = c
        .call(
            "tlaku_inspect_image",
            json!({"path": "c.png", "thumbnail": true}),
        )
        .await;
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);
}

/// PNG de 400 x 300 px: una espiral de líneas negras de 2 px sobre blanco (hecha en código).
fn spiral_png() -> Vec<u8> {
    use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let mut pixmap = Pixmap::new(400, 300).unwrap();
    pixmap.fill(Color::WHITE);
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    paint.anti_alias = false;
    let mut pb = PathBuilder::new();
    pb.move_to(200.0, 150.0);
    for i in 1..=300 {
        let t = f64::from(i) * 0.1;
        pb.line_to(
            (200.0 + 4.5 * t * t.cos()) as f32,
            (150.0 + 4.5 * t * t.sin()) as f32,
        );
    }
    let stroke = Stroke {
        width: 2.0,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &pb.finish().unwrap(),
        &paint,
        &stroke,
        Transform::identity(),
        None,
    );
    pixmap.encode_png().unwrap()
}

#[tokio::test]
async fn inspect_image_recommends_centerline_only_for_thin_even_strokes() {
    let dir = TempDir::new("m3-inspect-centerline");
    std::fs::write(dir.join("espiral.png"), spiral_png()).unwrap();
    std::fs::write(dir.join("c.png"), circle_png(300, 110.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let out = c
        .ok("tlaku_inspect_image", json!({"path": "espiral.png"}))
        .await;
    assert_eq!(out["suggested_trace"]["mode"], "centerline", "{out}");
    assert!(
        out["classification"]["next_step"]
            .as_str()
            .unwrap()
            .contains("mode \"centerline\""),
        "{out}"
    );
    // Un círculo relleno: sin recomendación (el campo ni aparece).
    let out = c.ok("tlaku_inspect_image", json!({"path": "c.png"})).await;
    assert!(out["suggested_trace"].get("mode").is_none(), "{out}");
    assert!(
        !out["classification"]["next_step"]
            .as_str()
            .unwrap()
            .contains("centerline"),
        "{out}"
    );
}

#[tokio::test]
async fn inspect_image_reads_an_image_object_and_respects_allowed_folders() {
    let dir = TempDir::new("m3-inspect-obj");
    let other = TempDir::new("m3-inspect-out");
    std::fs::write(dir.join("c.png"), circle_png(200, 70.0)).unwrap();
    std::fs::write(other.join("fuera.png"), circle_png(200, 70.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_import_image",
        json!({"doc_id": doc, "path": "c.png", "width_mm": 50, "id": "foto"}),
    )
    .await;
    let out = c
        .ok(
            "tlaku_inspect_image",
            json!({"doc_id": doc, "object_id": "foto"}),
        )
        .await;
    assert_eq!(out["object_size_mm"], json!([50.0, 50.0]));
    near(out["dpi"].as_f64().unwrap(), 101.6, 0.2, "dpi");
    // Fuera de las carpetas permitidas, y sin documento para un objeto.
    let outside = other.join("fuera.png");
    c.err(
        "tlaku_inspect_image",
        json!({"path": outside.to_str().unwrap()}),
    )
    .await;
    c.err("tlaku_inspect_image", json!({"object_id": "foto"}))
        .await;
    c.err("tlaku_inspect_image", json!({})).await;
}

// ------------------------------------------------------------------ comparar

async fn compare_setup() -> (Client, TempDir, String) {
    let dir = TempDir::new("m3-compare");
    std::fs::write(dir.join("ref.png"), rect_png()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = doc_with(
        &mut c,
        json!([{"op": "add_shape", "id": "r", "shape": "rect", "w_mm": 40, "h_mm": 20, "at": [10, 10]}]),
    )
    .await;
    (c, dir, doc)
}

#[tokio::test]
async fn compare_identical_shapes_gives_iou_one() {
    let (mut c, _dir, doc) = compare_setup().await;
    let out = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png"}),
        )
        .await;
    assert!(out["iou"].as_f64().unwrap() > 0.97, "{out}");
    assert_eq!(out["verdict"], "excellent");
    assert_eq!(out["alignment"]["mode"], "bbox");
    assert_eq!(out["cells"].as_array().unwrap().len(), 9);
    near(
        out["design_mm2"].as_f64().unwrap(),
        800.0,
        25.0,
        "área del diseño",
    );
    assert!(out["extra_mm2"].as_f64().unwrap() < 25.0);
    // 4 x 4 y sin imagen de diferencias por omisión.
    let r = c
        .call(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png", "grid": 4}),
        )
        .await;
    assert_eq!(r.structured()["cells"].as_array().unwrap().len(), 16);
    assert_eq!(r.content_types(), ["text"]);
}

#[tokio::test]
async fn compare_disjoint_gives_zero_and_half_shifted_gives_one_third() {
    let (mut c, dir, doc) = compare_setup().await;
    // La referencia entera en una caja de 50 x 25 mm; su forma ocupa el 80 % centrado.
    let far = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png", "reference_box_mm": [200, 200, 50, 25], "reference_box_of": "image"}),
        )
        .await;
    assert_eq!(far["iou"].as_f64().unwrap(), 0.0, "{far}");
    assert_eq!(far["verdict"], "poor");
    assert_eq!(far["alignment"]["mode"], "box");

    // La forma queda en x 30..70, y 10..30: la mitad del ancho corrida a la derecha.
    let shifted = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png", "reference_box_mm": [25, 7.5, 50, 25], "reference_box_of": "image",
                   "save_to": dir.join("dif.png").to_str().unwrap()}),
        )
        .await;
    near(shifted["iou"].as_f64().unwrap(), 1.0 / 3.0, 0.03, "IoU");
    near(shifted["extra_mm2"].as_f64().unwrap(), 400.0, 30.0, "sobra");
    near(
        shifted["missing_mm2"].as_f64().unwrap(),
        400.0,
        30.0,
        "falta",
    );
    // La imagen de diferencias quedó en la carpeta permitida.
    let png = shifted["diff_png_path"].as_str().unwrap();
    assert!(std::fs::metadata(png).unwrap().len() > 100);
    // Dónde difiere: la columna izquierda sobra, la derecha falta.
    let cells = shifted["cells"].as_array().unwrap();
    let sum = |col: u64, key: &str| -> f64 {
        cells
            .iter()
            .filter(|k| k["col"] == col)
            .map(|k| k[key].as_f64().unwrap())
            .sum()
    };
    assert!(
        sum(0, "extra_mm2") > 300.0 && sum(2, "missing_mm2") > 300.0,
        "{shifted}"
    );
    assert!(!shifted["worst"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn compare_validates_inputs_and_paths() {
    let (mut c, _dir, doc) = compare_setup().await;
    c.err("tlaku_compare_with_reference", json!({"doc_id": doc}))
        .await;
    c.err(
        "tlaku_compare_with_reference",
        json!({"doc_id": doc, "path": "ref.png", "grid": 5}),
    )
    .await;
    c.err(
        "tlaku_compare_with_reference",
        json!({"doc_id": doc, "path": "ref.png", "align": "placement"}),
    )
    .await;
    c.err(
        "tlaku_compare_with_reference",
        json!({"doc_id": doc, "path": "../x.png"}),
    )
    .await;
    c.err(
        "tlaku_compare_with_reference",
        json!({"doc_id": doc, "path": "ref.png", "save_to": "../dif.png"}),
    )
    .await;
    // Un documento sin contornos cerrados no se puede comparar.
    let empty = c.open_empty().await;
    c.err(
        "tlaku_compare_with_reference",
        json!({"doc_id": empty, "path": "ref.png"}),
    )
    .await;
}
