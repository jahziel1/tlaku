//! Etapa C (ronda 2): ajustes de grabado raster en `tlaku_set_layer`, `crop_px` de
//! `tlaku_import_image`, imágenes en `tlaku_render_view` y alineación de
//! `tlaku_compare_with_reference`.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

/// PNG de 300 x 200 px: fondo blanco, una "L" gruesa asimétrica (no centrada, con márgenes
/// distintos) y una mota negra suelta en una esquina.
fn blob_png(with_speck: bool) -> Vec<u8> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
    let mut pixmap = Pixmap::new(300, 200).unwrap();
    pixmap.fill(Color::WHITE);
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    paint.anti_alias = false;
    let mut rect = |x: f32, y: f32, w: f32, h: f32| {
        let path = PathBuilder::from_rect(Rect::from_xywh(x, y, w, h).unwrap());
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    };
    rect(40.0, 30.0, 60.0, 130.0);
    rect(40.0, 110.0, 180.0, 50.0);
    if with_speck {
        rect(290.0, 5.0, 3.0, 3.0);
    }
    pixmap.encode_png().unwrap()
}

/// Gradiente horizontal de 100 x 100 px (gris de 0 a 255).
fn gradient_png() -> Vec<u8> {
    let img = image::GrayImage::from_fn(100, 100, |x, _| image::Luma([(x * 255 / 99) as u8]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn bbox(v: &Value) -> [f64; 4] {
    let a = &v["bbox_mm"];
    [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())
}

// ------------------------------------------------------------------ 1. ajustes de grabado

#[tokio::test]
async fn set_layer_image_settings_are_stored_validated_and_reported() {
    let dir = TempDir::new("photos-layer");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let out = c
        .ok(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "Foto", "mode": "image", "speed_mm_min": 3000, "power_pct": 40,
                   "image": {"mode": "jarvis", "brightness": 0.2, "contrast": -0.1, "gamma": 1.4,
                             "invert": true, "dot_width": 0.1, "interval_mm": 0.08, "denoise": 2}}),
        )
        .await;
    let img = &out["layer"]["image"];
    assert_eq!(img["mode"], "jarvis");
    near(img["brightness"].as_f64().unwrap(), 0.2, 1e-9, "brillo");
    near(img["contrast"].as_f64().unwrap(), -0.1, 1e-9, "contraste");
    near(img["gamma"].as_f64().unwrap(), 1.4, 1e-9, "gamma");
    assert_eq!(img["invert"], true);
    near(
        img["interval_mm"].as_f64().unwrap(),
        0.08,
        1e-9,
        "intervalo",
    );
    let changed = out["changed"].to_string();
    assert!(
        changed.contains("image.mode") && changed.contains("image.gamma"),
        "{out}"
    );

    // Se guardó en el documento: otra lectura lo ve y un cambio parcial conserva el resto.
    let again = c
        .ok(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "Foto", "image": {"mode": "halftone", "halftone_cell": 0.6}}),
        )
        .await;
    assert_eq!(again["layer"]["image"]["mode"], "halftone");
    near(
        again["layer"]["image"]["brightness"].as_f64().unwrap(),
        0.2,
        1e-9,
        "lo demás se conserva",
    );
    // Sin cambios: no sube la revisión.
    let same = c
        .ok(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "Foto", "image": {"mode": "halftone"}}),
        )
        .await;
    assert_eq!(same["revision"], again["revision"]);
    assert!(same["changed"].as_array().unwrap().is_empty());

    // Rangos y nombres inválidos.
    for bad in [
        json!({"brightness": 1.5}),
        json!({"contrast": -2}),
        json!({"gamma": 0}),
        json!({"threshold": 3}),
        json!({"denoise": 99}),
        json!({"mode": "sepia"}),
        json!({"interval_mm": 0}),
        json!({"whatever": 1}),
    ] {
        let e = c
            .err(
                "tlaku_set_layer",
                json!({"doc_id": doc, "layer": "Foto", "image": bad}),
            )
            .await;
        assert!(!e.is_empty());
    }
    // Un solo paso de deshacer.
    let before = again["revision"].as_u64().unwrap();
    let u = c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert!(u["revision"].as_u64().unwrap() != before || u.to_string().contains("undid"));
}

// ------------------------------------------------------------------ 2. recorte

#[tokio::test]
async fn import_image_crop_px_sizes_the_cropped_area() {
    let dir = TempDir::new("photos-crop");
    std::fs::write(dir.join("foto.png"), blob_png(false)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    // 300 x 200 px; recorte 100 x 100 px a 50 mm de ancho: 50 x 50 mm, sin estirar.
    let r = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "foto.png", "width_mm": 50, "crop_px": [30, 20, 100, 100], "at": [5, 5]}),
        )
        .await;
    near(r["size_mm"][0].as_f64().unwrap(), 50.0, 1e-6, "ancho");
    near(r["size_mm"][1].as_f64().unwrap(), 50.0, 1e-6, "alto");
    assert_eq!(r["image_px"], json!([100, 100]));
    let b = bbox(&r);
    near(b[0], 5.0, 1e-6, "x");
    near(b[3] - b[1], 50.0, 1e-6, "caja");
    let copy = r["cropped_file"].as_str().unwrap();
    let (w, h) = image::image_dimensions(copy).unwrap();
    assert_eq!((w, h), (100, 100));
    assert!(copy.contains("crop-30-20-100-100"), "{copy}");
    // El objeto apunta a la copia recortada.
    let objs = c
        .ok("tlaku_list_objects", json!({"doc_id": doc}))
        .await
        .to_string();
    assert!(objs.contains("image_1"), "{objs}");

    // Fuera de la imagen o vacío.
    for bad in [
        json!([250, 0, 100, 100]),
        json!([0, 0, 0, 10]),
        json!([0, 190, 10, 20]),
    ] {
        let e = c
            .err(
                "tlaku_import_image",
                json!({"doc_id": doc, "path": "foto.png", "width_mm": 50, "crop_px": bad}),
            )
            .await;
        assert!(e.contains("crop_px"), "{e}");
    }

    // Las dos medidas con otra proporción: no se estira, se sugiere crop_px.
    let e = c
        .err(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "foto.png", "width_mm": 90, "height_mm": 90}),
        )
        .await;
    assert!(e.contains("crop_px") && e.contains("stretched"), "{e}");
    // Las dos medidas que respetan la proporción valen.
    let ok = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "foto.png", "width_mm": 90, "height_mm": 60}),
        )
        .await;
    near(ok["size_mm"][1].as_f64().unwrap(), 60.0, 1e-6, "alto");
    // Con el recorte a esa proporción sí.
    let sq = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "foto.png", "width_mm": 90, "height_mm": 90,
                   "crop_px": [50, 0, 200, 200]}),
        )
        .await;
    near(sq["size_mm"][0].as_f64().unwrap(), 90.0, 1e-6, "ancho");
    near(sq["size_mm"][1].as_f64().unwrap(), 90.0, 1e-6, "alto");
}

// ------------------------------------------------------------------ 3. vista con imágenes

fn dark_pixels(png: &str, x0: u32, y0: u32, x1: u32, y1: u32) -> (usize, usize) {
    let img = image::open(png).unwrap().to_rgba8();
    let mut dark = 0;
    let mut total = 0;
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            total += 1;
            if img.get_pixel(x, y).0[0] < 100 {
                dark += 1;
            }
        }
    }
    (dark, total)
}

#[tokio::test]
async fn render_view_draws_raster_images() {
    let dir = TempDir::new("photos-render");
    std::fs::write(dir.join("foto.png"), blob_png(false)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_import_image",
        json!({"doc_id": doc, "path": "foto.png", "width_mm": 90, "at": [0, 0]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_render_view",
            json!({"doc_id": doc, "grid": false, "max_px": 600, "region_mm": [0, 0, 90, 60]}),
        )
        .await;
    assert_eq!(r["images_drawn"], 1, "{r}");
    let png = r["png_path"].as_str().unwrap();
    // La L negra ocupa unos 25 % de la imagen: hay mucho negro, no solo un recuadro.
    let (w, h) = (
        r["width_px"].as_u64().unwrap() as u32,
        r["height_px"].as_u64().unwrap() as u32,
    );
    let (dark, total) = dark_pixels(png, 0, 0, w, h);
    assert!(
        dark * 100 / total > 20,
        "la imagen no se dibujó: {dark}/{total}"
    );
    // Dentro del brazo vertical de la L (px 40..100, 30..160 de 300 x 200) es negro y a la
    // derecha del brazo, arriba, es blanco.
    let img = image::open(png).unwrap().to_rgba8();
    let at = |ux: f64, uy: f64| {
        img.get_pixel(
            (ux / 300.0 * w as f64) as u32,
            (uy / 200.0 * h as f64) as u32,
        )
        .0[0]
    };
    assert!(at(70.0, 60.0) < 60, "dentro de la L");
    assert!(at(200.0, 60.0) > 200, "fuera de la L");
}

#[tokio::test]
async fn render_view_applies_the_image_layer_adjustments() {
    let dir = TempDir::new("photos-render-adj");
    std::fs::write(dir.join("grad.png"), gradient_png()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let imp = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "grad.png", "width_mm": 50, "at": [0, 0]}),
        )
        .await;
    let name = imp["layer"].as_str().unwrap().to_string();
    let view = json!({"doc_id": doc, "grid": false, "max_px": 200, "region_mm": [0, 0, 50, 50]});
    let plain = c.ok("tlaku_render_view", view.clone()).await;
    // Invertir la capa de imagen invierte el gris dibujado.
    c.ok(
        "tlaku_set_layer",
        json!({"doc_id": doc, "layer": name, "image": {"invert": true}}),
    )
    .await;
    let inv = c.ok("tlaku_render_view", view).await;
    let left = |v: &Value| {
        image::open(v["png_path"].as_str().unwrap())
            .unwrap()
            .to_rgba8()
            .get_pixel(20, 100)
            .0[0]
    };
    assert!(left(&plain) < 60, "izquierda oscura: {}", left(&plain));
    assert!(
        left(&inv) > 190,
        "izquierda clara al invertir: {}",
        left(&inv)
    );
}

// ------------------------------------------------------------------ 4. comparar

async fn traced_blob(c: &mut Client, dir: &TempDir, speck: bool) -> String {
    std::fs::write(dir.join("fuente.png"), blob_png(speck)).unwrap();
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "fuente.png", "width_mm": 90, "at": [10, 10], "id": "forma",
               "preview": false, "speckle_px": 8}),
    )
    .await;
    doc
}

#[tokio::test]
async fn compare_after_rescale_and_move_stays_aligned_by_default() {
    let dir = TempDir::new("photos-compare");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = traced_blob(&mut c, &dir, false).await;
    // Reescalada (x1.7) y movida.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "transform", "ids": ["forma"], "scale": 1.7, "move_mm": [140, 55]}]}),
    )
    .await;
    let out = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "fuente.png"}),
        )
        .await;
    assert!(out["iou"].as_f64().unwrap() > 0.93, "{out}");
    assert_eq!(out["alignment"]["mode"], "bbox");
    assert!(
        out["alignment"]["method"].as_str().unwrap().contains("ink"),
        "{out}"
    );
}

#[tokio::test]
async fn compare_ignores_specks_when_fitting_the_boxes() {
    let dir = TempDir::new("photos-compare-speck");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = traced_blob(&mut c, &dir, true).await;
    let out = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "fuente.png"}),
        )
        .await;
    assert!(out["iou"].as_f64().unwrap() > 0.93, "con mota: {out}");
}

#[tokio::test]
async fn compare_reference_box_is_the_shape_box_and_reference_crop_works() {
    let dir = TempDir::new("photos-compare-box");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = traced_blob(&mut c, &dir, false).await;
    let ids = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    let b = ids["objects"][0]["bbox_mm"].clone();
    let bx = [
        b[0].as_f64().unwrap(),
        b[1].as_f64().unwrap(),
        b[2].as_f64().unwrap() - b[0].as_f64().unwrap(),
        b[3].as_f64().unwrap() - b[1].as_f64().unwrap(),
    ];
    // La caja de la forma de la referencia = la caja del diseño: IoU alto aunque la imagen tenga márgenes.
    let out = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "fuente.png", "reference_box_mm": bx}),
        )
        .await;
    assert!(out["iou"].as_f64().unwrap() > 0.93, "{out}");
    assert_eq!(out["alignment"]["mode"], "box");
    // Con la imagen entera en esa caja, no.
    let whole = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "fuente.png", "reference_box_mm": bx, "reference_box_of": "image"}),
        )
        .await;
    assert!(whole["iou"].as_f64().unwrap() < 0.8, "{whole}");
    // Recortar la referencia a la parte de la barra horizontal de la L que no es el brazo (px 100..220 x 110..160, con margen blanco) y compararla con
    // un rectángulo de la misma proporción: sin recorte la forma entera no se parece.
    let doc2 = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc2, "ops": [{"op": "add_shape", "id": "barra", "shape": "rect", "w_mm": 60, "h_mm": 25, "at": [0, 0]}]}),
    )
    .await;
    let cropped = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc2, "path": "fuente.png", "reference_crop_px": [100, 100, 190, 70]}),
        )
        .await;
    assert!(cropped["iou"].as_f64().unwrap() > 0.95, "{cropped}");
    assert_eq!(
        cropped["alignment"]["reference_crop_px"],
        json!([100, 100, 190, 70])
    );
    let uncropped = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc2, "path": "fuente.png"}),
        )
        .await;
    assert!(uncropped["iou"].as_f64().unwrap() < 0.6, "{uncropped}");
    c.err(
        "tlaku_compare_with_reference",
        json!({"doc_id": doc2, "path": "fuente.png", "reference_crop_px": [250, 0, 100, 10]}),
    )
    .await;
}

// ------------------------------------------------------------------ 5. split

#[tokio::test]
async fn split_separates_regions_keeping_holes_and_open_strokes() {
    let dir = TempDir::new("photos-split");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Un objeto: A (con un hueco y una isla dentro del hueco), B (un cuadrado suelto) y un trazo abierto.
    let d = "M0 0 L40 0 L40 40 L0 40 Z M10 10 L10 30 L30 30 L30 10 Z M15 15 L25 15 L25 25 L15 25 Z \
             M60 0 L80 0 L80 20 L60 20 Z M100 0 L120 10";
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "add_shape", "id": "mapa", "shape": "path", "d": d, "layer": "Estados"},
            {"op": "add_shape", "id": "otro", "shape": "rect", "w_mm": 5, "h_mm": 5, "at": [200, 0]}]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "split", "ids": "mapa"}]}),
        )
        .await;
    assert_eq!(r["deleted"], json!(["mapa"]), "{r}");
    // A con su hueco, la isla, B y el trazo abierto: 4 piezas.
    assert_eq!(r["created"].as_array().unwrap().len(), 4, "{r}");
    assert_eq!(r["created"][0], "mapa_1");
    let note = r["results"][0]["notes"].to_string();
    assert!(
        note.contains("4 pieces") && note.contains("group 'mapa'"),
        "{note}"
    );
    let objs = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    let list = objs["objects"].as_array().unwrap();
    assert_eq!(list.len(), 5, "{objs}");
    let piece = |id: &str| list.iter().find(|o| o["id"] == id).unwrap().clone();
    for id in ["mapa_1", "mapa_2", "mapa_3", "mapa_4"] {
        assert_eq!(piece(id)["group"], "mapa", "{id}");
        assert_eq!(piece(id)["layer"], "Estados", "{id}");
    }
    // La primera lleva el contorno exterior y su hueco (2 contornos); la isla va aparte.
    let a = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "mapa_1"}))
        .await;
    assert_eq!(a["object"]["contours"], 2, "{a}");
    near(
        piece("mapa_1")["bbox_mm"][2].as_f64().unwrap(),
        40.0,
        0.01,
        "caja de A",
    );
    let isla = piece("mapa_2");
    near(isla["bbox_mm"][0].as_f64().unwrap(), 15.0, 0.01, "isla");
    // El grupo entero responde a su id.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "transform", "ids": ["mapa"], "move_mm": [0, 50]}]}),
    )
    .await;

    // Un objeto de una sola pieza no cambia; sin huecos cada contorno es un objeto.
    let again = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "split", "ids": "otro"}]}),
        )
        .await;
    assert!(!again["applied"].as_bool().unwrap(), "{again}");
    let all = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "split", "ids": ["mapa_1"], "keep_holes": false}]}),
        )
        .await;
    assert_eq!(all["created"].as_array().unwrap().len(), 2, "{all}");
    // Deshacer devuelve el objeto de antes en un solo paso.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    let back = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert_eq!(back["objects"].as_array().unwrap().len(), 5);
}
