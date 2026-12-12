//! Ronda 3, etapa B: `tlaku_trace_image` con `mode: "centerline"` (el eje de cada trazo).

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};
use std::io::Cursor;

fn png_of(img: image::GrayImage) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn seg_dist(x: f64, y: f64, a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
}

/// Una X de trazos de 6 px sobre blanco (200 x 200 px) y un círculo de trazo a la derecha.
fn drawing() -> Vec<u8> {
    let lines = [((20.0, 20.0), (80.0, 180.0)), ((80.0, 20.0), (20.0, 180.0))];
    png_of(image::GrayImage::from_fn(300, 200, |x, y| {
        let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let on_x = lines.iter().any(|&(a, b)| seg_dist(px, py, a, b) <= 3.0);
        let ring = ((px - 220.0).hypot(py - 100.0) - 60.0).abs() <= 3.0;
        image::Luma([if on_x || ring { 0 } else { 255 }])
    }))
}

async fn objects(c: &mut Client, doc: &str) -> Vec<Value> {
    let r = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    r["objects"].as_array().unwrap().clone()
}

#[tokio::test]
async fn centerline_gives_open_lines_and_a_closed_loop_in_a_line_layer() {
    let dir = TempDir::new("cl-basic");
    std::fs::write(dir.join("d.png"), drawing()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 150, "mode": "centerline",
                   "id": "cl", "preview": false}),
        )
        .await;
    // Por omisión, la primera capa de línea (Corte), no la de grabado.
    assert_eq!(r["layer"], "Corte", "{r}");
    let objs = objects(&mut c, &doc).await;
    // La X (2 trazos) y el círculo (1 lazo cerrado).
    assert_eq!(objs.len(), 3, "{r}");
    let closed = objs.iter().filter(|o| o["closed"] == true).count();
    assert_eq!(closed, 1, "{objs:?}");
    // El calco mide lo pedido: 150 mm de ancho para la caja de todas las formas.
    let bb: Vec<f64> = r["bbox_mm"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert!((bb[2] - bb[0] - 150.0).abs() < 0.5, "{r}");
    // Un solo paso de deshacer.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert_eq!(objects(&mut c, &doc).await.len(), 0);
    // En una capa de relleno avisa: las líneas abiertas no se cortan ni se marcan ahí.
    let r2 = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 150, "mode": "centerline",
                   "layer": "Grabado", "preview": false}),
        )
        .await;
    assert!(r2["warnings"].to_string().contains("line mode"), "{r2}");
}

#[tokio::test]
async fn centerline_works_with_a_polygon_region_and_spur_px() {
    let dir = TempDir::new("cl-region");
    std::fs::write(dir.join("d.png"), drawing()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Solo el círculo, con el polígono alrededor.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 60, "mode": "centerline",
                   "spur_px": 8, "preview": false,
                   "region_polygon_px": [[150, 20], [290, 20], [290, 180], [150, 180]]}),
        )
        .await;
    assert_eq!(r["shapes"], 1, "{r}");
    let objs = objects(&mut c, &doc).await;
    assert_eq!(objs.len(), 1);
    assert_eq!(objs[0]["closed"], true, "{objs:?}");
    // Con un rectángulo, igual.
    let doc2 = c.open_empty().await;
    let r2 = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc2, "path": "d.png", "width_mm": 60, "mode": "centerline",
                   "region_px": [150, 20, 140, 160]}),
        )
        .await;
    assert_eq!(r2["shapes"], 1, "{r2}");
}

#[tokio::test]
async fn centerline_errors_say_what_to_do() {
    let dir = TempDir::new("cl-errors");
    std::fs::write(dir.join("d.png"), drawing()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let e = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 60, "mode": "centerline",
                   "levels": [0.5]}),
        )
        .await;
    assert!(e.contains("centerline") && e.contains("levels"), "{e}");
    let e = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 60, "spur_px": 3}),
        )
        .await;
    assert!(e.contains("spur_px") && e.contains("centerline"), "{e}");
    assert_eq!(objects(&mut c, &doc).await.len(), 0);
}
