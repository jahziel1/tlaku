//! Ronda 4, segunda vuelta (E): prefijos `*` en los `ids` de todas las herramientas, recomendación
//! de las fotos, `duplicate` sin `new_ids`, tolerancia de `outside_bed`, `flatten` y astillas de
//! `fill_holes`.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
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

fn ref_png() -> Vec<u8> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
    let mut pixmap = Pixmap::new(200, 100).unwrap();
    pixmap.fill(Color::WHITE);
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    paint.anti_alias = false;
    let path = PathBuilder::from_rect(Rect::from_xywh(20.0, 20.0, 60.0, 60.0).unwrap());
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    pixmap.encode_png().unwrap()
}

// ------------------------------------------------------------------ 1. prefijos en todas partes

#[tokio::test]
async fn id_prefixes_work_in_every_tool_with_ids() {
    let dir = TempDir::new("r4e-prefix");
    std::fs::write(dir.join("ref.png"), ref_png()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    apply(
        &mut c,
        &doc,
        json!([
            {"op": "add_shape", "id": "p_1", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [5, 5]},
            {"op": "add_shape", "id": "p_2", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [40, 5]},
            {"op": "add_shape", "id": "q_1", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [80, 5]},
        ]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_render_view",
            json!({"doc_id": doc, "ids": ["p_*"], "max_px": 300}),
        )
        .await;
    assert!(r["png_path"].is_string(), "{r}");
    let r = c
        .ok("tlaku_check_design", json!({"doc_id": doc, "ids": ["p_*"]}))
        .await;
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": ["p_*"], "estimate_time": false}),
        )
        .await;
    assert_eq!(r["objects"].as_array().unwrap().len(), 2, "{r}");
    let r = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "ref.png", "ids": ["p_*"]}),
        )
        .await;
    assert!(r["iou"].is_number(), "{r}");
    let out = dir.join("p.svg");
    c.ok(
        "tlaku_export",
        json!({"doc_id": doc, "path": out.to_str().unwrap(), "ids": ["p_*"]}),
    )
    .await;
    assert!(out.exists());
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": doc, "ids": ["p_*"], "dry_run": true}),
        )
        .await;
    assert!(r.to_string().contains("p_1"), "{r}");
    // Un prefijo sin coincidencias sigue siendo un error claro.
    let e = c
        .err(
            "tlaku_render_view",
            json!({"doc_id": doc, "ids": ["zzz_*"]}),
        )
        .await;
    assert!(e.contains("zzz_*"), "{e}");
}

// ------------------------------------------------------------------ 2. fotos

#[tokio::test]
async fn photo_recommendation_points_to_segmentation_for_layered_art() {
    let dir = TempDir::new("r4e-photo");
    let img = image::GrayImage::from_fn(100, 100, |x, _| image::Luma([(x * 255 / 99) as u8]));
    img.save(dir.join("foto.png")).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let r = c
        .ok("tlaku_inspect_image", json!({"path": "foto.png"}))
        .await;
    assert_eq!(r["classification"]["kind"], json!("photo"), "{r}");
    let step = r.to_string();
    assert!(
        step.contains("tlaku_segment_image") && step.contains("image_frame_mm"),
        "{r}"
    );
}

// ------------------------------------------------------------------ 3. duplicate

#[tokio::test]
async fn duplicate_with_count_and_empty_new_ids_generates_the_ids() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    apply(
        &mut c,
        &doc,
        json!([{"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 10, "h_mm": 10}]),
    )
    .await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "duplicate", "ids": "a", "new_ids": [], "count": 3, "offset_mm": [15, 0]}]),
    )
    .await;
    assert_eq!(r["object_count"], json!(4), "{r}");
    assert_eq!(
        r["created"],
        json!(["a_copy_1", "a_copy_2", "a_copy_3"]),
        "{r}"
    );
}

// ------------------------------------------------------------------ 4. outside_bed

#[tokio::test]
async fn outside_bed_tolerates_hundredths_of_a_millimeter() {
    let mut c = Client::start(&[]).await;
    let r = c
        .ok("tlaku_open_document", json!({"bed_mm": [100, 100]}))
        .await;
    let doc = r["doc_id"].as_str().unwrap().to_string();
    apply(
        &mut c,
        &doc,
        json!([
            {"op": "add_shape", "id": "ok", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [-0.01, 10]},
            {"op": "add_shape", "id": "bad", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [-0.2, 40]},
        ]),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let hits: Vec<&Value> = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "outside_bed")
        .collect();
    assert_eq!(hits.len(), 1, "{rep}");
    assert_eq!(hits[0]["objects"], json!(["bad"]), "{rep}");
}

// ------------------------------------------------------------------ 5. flatten

#[tokio::test]
async fn flatten_cuts_each_object_by_what_is_painted_on_top() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    apply(
        &mut c,
        &doc,
        json!([
            // Tres capas: b tapa media a, c tapa la mitad de b; `gone` queda del todo bajo c;
            // `far` no toca a nadie.
            {"op": "add_shape", "id": "s_a", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [0, 0]},
            {"op": "add_shape", "id": "s_b", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [10, 0]},
            {"op": "add_shape", "id": "s_gone", "shape": "rect", "w_mm": 5, "h_mm": 5, "at": [22, 5]},
            {"op": "add_shape", "id": "s_c", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [20, 0]},
            {"op": "add_shape", "id": "s_far", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [100, 0]},
        ]),
    )
    .await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "flatten", "ids": ["s_a", "s_b", "s_gone", "s_c", "s_far"]}]),
    )
    .await;
    assert_eq!(r["deleted"], json!(["s_gone"]), "{r}");
    assert!(notes(&r, 0).contains("s_gone"), "{r}");
    near(
        area(&mut c, &doc, "s_a").await,
        200.0,
        0.2,
        "a pierde la mitad",
    );
    near(
        area(&mut c, &doc, "s_b").await,
        200.0,
        0.2,
        "b pierde la mitad",
    );
    near(
        area(&mut c, &doc, "s_c").await,
        400.0,
        0.2,
        "c queda entera",
    );
    near(area(&mut c, &doc, "s_far").await, 100.0, 0.2, "far intacta");
    // Con prefijo: el orden es el del documento; ya aplanado no cambia nada.
    let r = apply(&mut c, &doc, json!([{"op": "flatten", "ids": ["s_*"]}])).await;
    assert!(notes(&r, 0).contains("nothing changed"), "{r}");
    near(area(&mut c, &doc, "s_a").await, 200.0, 0.2, "a igual");
    // Un solo objeto no es un orden.
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "flatten", "ids": "s_a"}]}),
        )
        .await;
    assert!(e.contains("at least 2"), "{e}");
}

// ------------------------------------------------------------------ 6. fill_holes: astillas

#[tokio::test]
async fn fill_holes_discards_sliver_pieces() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    apply(
        &mut c,
        &doc,
        json!([
            // Cuadrado de 40 con un hueco de 10, y una astilla de 30 x 0,05 mm junto a él.
            {"op": "add_shape", "id": "f", "shape": "path",
             "d": "M0 0H40V40H0Z M10 10H20V20H10Z M50 0H80V0.05H50Z"},
        ]),
    )
    .await;
    let r = apply(&mut c, &doc, json!([{"op": "fill_holes", "ids": "f"}])).await;
    let n = notes(&r, 0);
    assert!(n.contains("filled 1 hole") && n.contains("1 sliver"), "{n}");
    near(area(&mut c, &doc, "f").await, 1600.0, 0.5, "f");
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "f"}))
        .await;
    assert_eq!(o["object"]["contours"], 1, "{o}");
}
