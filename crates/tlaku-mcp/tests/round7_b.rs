//! Ronda 7 (B): caja del calco de una imagen llena, máscara llena/vacía en compare, color por
//! objeto en el render y qué incluye cada capa acumulada de segment_image.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};
use std::io::Cursor;

fn gray_png(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let img = image::GrayImage::from_fn(w, h, |x, y| image::Luma([f(x, y)]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn bbox(v: &Value) -> [f64; 4] {
    [0, 1, 2, 3].map(|i| v["bbox_mm"][i].as_f64().unwrap())
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

// ------------------------------------------------------------------ 1. caja del calco

#[tokio::test]
async fn a_full_image_traces_to_its_exact_pixel_proportions_and_says_so() {
    let dir = TempDir::new("r7b-trace");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // 1920 x 1446 px no es 4:3: 200 mm de ancho dan 150,625 mm de alto (por diseño, no 150).
    std::fs::write(
        dir.join("full.png"),
        gray_png(1920, 1446, |x, y| (((x / 7 + y / 5) % 3) * 20) as u8),
    )
    .unwrap();
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "full.png", "width_mm": 200, "preview": false, "speckle_px": 4}),
        )
        .await;
    let b = bbox(&r);
    near(b[2] - b[0], 200.0, 0.01, "ancho");
    near(b[3] - b[1], 150.625, 0.01, "alto = 200 x 1446 / 1920");
    assert!(
        r["warnings"].to_string().find("image_frame_mm").is_none(),
        "{r}"
    );

    // Con un borde claro la forma no llena la imagen: el aviso lo dice y da la salida exacta.
    std::fs::write(
        dir.join("edge.png"),
        gray_png(1920, 1446, |x, y| {
            if x < 8 || y < 8 || x >= 1912 || y >= 1438 {
                255
            } else {
                30
            }
        }),
    )
    .unwrap();
    let reply = c
        .call(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "edge.png", "width_mm": 200, "preview": false}),
        )
        .await;
    assert!(!reply.is_error(), "{}", reply.text());
    let text = reply.text();
    assert!(
        text.contains("whole image area is") && text.contains("image_frame_mm"),
        "{text}"
    );
    let r = reply.structured().clone();
    assert!(
        r["size_mm"][0].as_f64().unwrap() > 200.5,
        "el área entera es mayor: {r}"
    );
    // Con image_frame_mm el área entera mide justo lo pedido.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "edge.png", "image_frame_mm": {"x": 0, "y": 0, "width": 200}, "preview": false}),
        )
        .await;
    near(
        r["size_mm"][0].as_f64().unwrap(),
        200.0,
        1e-6,
        "ancho del área",
    );
    near(
        r["size_mm"][1].as_f64().unwrap(),
        150.625,
        1e-6,
        "alto del área",
    );
}

// ------------------------------------------------------------------ 2. máscara uniforme

async fn rect_doc(c: &mut Client) -> String {
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "add_shape", "id": "sky", "shape": "rect", "w_mm": 100, "h_mm": 60, "at": [0, 0]}
        ]}),
    )
    .await;
    doc
}

#[tokio::test]
async fn an_all_black_mask_is_a_valid_full_shape() {
    let dir = TempDir::new("r7b-cmp-black");
    std::fs::write(dir.join("black.png"), gray_png(200, 120, |_, _| 0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = rect_doc(&mut c).await;
    let r = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "black.png"}),
        )
        .await;
    assert!(r["iou"].as_f64().unwrap() > 0.97, "{r}");
}

#[tokio::test]
async fn an_all_white_mask_is_an_empty_shape_with_iou_zero_not_an_error() {
    let dir = TempDir::new("r7b-cmp-white");
    std::fs::write(dir.join("white.png"), gray_png(200, 120, |_, _| 255)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = rect_doc(&mut c).await;
    let r = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "white.png"}),
        )
        .await;
    assert_eq!(r["iou"].as_f64().unwrap(), 0.0, "{r}");
    assert!(r["warnings"].to_string().contains("empty mask"), "{r}");
    // Una imagen que no es uniforme sin forma al umbral dado sigue siendo un error útil.
    std::fs::write(
        dir.join("light.png"),
        gray_png(200, 120, |x, _| 200 + (x % 3) as u8 * 20),
    )
    .unwrap();
    let msg = c
        .err(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "light.png", "threshold": 0.3, "invert": false}),
        )
        .await;
    assert!(msg.contains("no shape"), "{msg}");
}

// ------------------------------------------------------------------ 3. color por objeto

#[tokio::test]
async fn color_by_object_paints_each_piece_with_its_own_color() {
    let dir = TempDir::new("r7b-render");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [0, 0]},
            {"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [30, 0]},
        ]}),
    )
    .await;
    // Por capa (por omisión): las dos piezas llevan el mismo color.
    let by_layer = c
        .ok("tlaku_render_view", json!({"doc_id": doc, "grid": false}))
        .await;
    assert!(by_layer.get("object_colors").is_none(), "{by_layer}");
    let by_obj = c
        .ok(
            "tlaku_render_view",
            json!({"doc_id": doc, "grid": false, "color_by": "object"}),
        )
        .await;
    let colors = by_obj["object_colors"].as_array().unwrap();
    assert_eq!(colors.len(), 2, "{by_obj}");
    assert_ne!(colors[0]["color"], colors[1]["color"], "{by_obj}");
    assert_eq!(colors[0]["id"], "a");
    // Los colores aparecen de verdad en el PNG: dentro de cada pieza hay un tono distinto.
    let img = image::open(by_obj["png_path"].as_str().unwrap())
        .unwrap()
        .to_rgb8();
    let v = &by_obj["view_mm"];
    let (x0, y1, ppm) = (
        v[0].as_f64().unwrap(),
        v[3].as_f64().unwrap(),
        by_obj["px_per_mm"].as_f64().unwrap(),
    );
    let px = |x: f64, y: f64| *img.get_pixel(((x - x0) * ppm) as u32, ((y1 - y) * ppm) as u32);
    let (pa, pb) = (px(10.0, 10.0), px(40.0, 10.0));
    assert_ne!(pa, pb, "las dos piezas deben tener relleno distinto");
    assert_ne!(pa, image::Rgb([255, 255, 255]), "con relleno");
    let l = image::open(by_layer["png_path"].as_str().unwrap())
        .unwrap()
        .to_rgb8();
    let lp = |x: f64, y: f64| *l.get_pixel(((x - x0) * ppm) as u32, ((y1 - y) * ppm) as u32);
    assert_eq!(lp(10.0, 10.0), lp(40.0, 10.0));
}

// ------------------------------------------------------------------ 4. cumulative

fn png_of(img: image::RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn black_pct(path: &str) -> f64 {
    let img = image::open(path).unwrap().to_luma8();
    img.pixels().filter(|p| p.0[0] < 128).count() as f64 * 100.0
        / (img.width() * img.height()) as f64
}

#[tokio::test]
async fn cumulative_masks_hold_what_is_in_front_and_exclude_clusters_removes_groups() {
    let dir = TempDir::new("r7b-seg");
    // Cuatro bandas planas: cielo, montaña, bosque, suelo (grupos 1 a 4 de arriba abajo).
    let base = [
        [110u8, 170, 230],
        [125, 125, 130],
        [40, 110, 50],
        [120, 80, 50],
    ];
    std::fs::write(
        dir.join("p.png"),
        png_of(image::RgbImage::from_fn(120, 100, |_, y| {
            image::Rgb(base[(y / 25) as usize])
        })),
    )
    .unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let r = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4, "preview": false,
            "cumulative": true,
            "write_masks": [
                {"name": "sky", "clusters": [1]},
                {"name": "mountain", "clusters": [2]},
                {"name": "forest", "clusters": [3], "exclude_clusters": [4]},
                {"name": "ground", "clusters": [4]},
            ]}),
        )
        .await;
    let masks = r["masks"].as_array().unwrap();
    // sky = 1+2+3+4 menos nada; forest pidió quitar el 4 (que viene de ground, delante de él).
    assert_eq!(masks[0]["clusters"], json!([1, 2, 3, 4]), "{r}");
    assert_eq!(masks[1]["clusters"], json!([2, 3, 4]), "{r}");
    assert_eq!(masks[2]["clusters"], json!([3]), "{r}");
    assert_eq!(masks[3]["clusters"], json!([4]), "{r}");
    near(
        black_pct(masks[2]["path"].as_str().unwrap()),
        25.0,
        2.0,
        "forest",
    );
    near(
        black_pct(masks[0]["path"].as_str().unwrap()),
        100.0,
        0.1,
        "sky llena",
    );
    // Un grupo inexistente se rechaza.
    let msg = c
        .err(
            "tlaku_segment_image",
            json!({"path": "p.png", "write_masks": [{"name": "x", "clusters": [1], "exclude_clusters": [9]}]}),
        )
        .await;
    assert!(msg.contains("exclude_clusters"), "{msg}");
}
