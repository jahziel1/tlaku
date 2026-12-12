//! Ronda 4, etapa A: trazos alineados (`image_frame_mm`), regiones elípticas, comparación que no
//! engaña (umbral del calco, plantillas, capas enteras) y `inspect_image` con emblemas planos.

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

fn png_of(img: image::DynamicImage) -> Vec<u8> {
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn gray_png(img: image::GrayImage) -> Vec<u8> {
    png_of(image::DynamicImage::ImageLuma8(img))
}

/// 400 x 200 px, blanco con dos cuadrados negros: A en x 40..120, y 40..120 y B en x 280..360, y 60..160.
fn two_blocks() -> Vec<u8> {
    gray_png(image::GrayImage::from_fn(400, 200, |x, y| {
        let a = (40..120).contains(&x) && (40..120).contains(&y);
        let b = (280..360).contains(&x) && (60..160).contains(&y);
        image::Luma([if a || b { 0 } else { 255 }])
    }))
}

/// Un marco de 200 x 200 mm de ancho a 0,5 mm por píxel, con la esquina en (10, 20).
fn frame() -> Value {
    json!({"x": 10, "y": 20, "width": 200})
}

// ------------------------------------------------------------------ 1. marco de la imagen

#[tokio::test]
async fn framed_traces_land_where_they_are_in_the_image() {
    let dir = TempDir::new("r4-frame");
    std::fs::write(dir.join("blocks.png"), two_blocks()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Dos llamadas con regiones distintas y el mismo marco: sin reescalar a mano.
    let a = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame(),
                   "region_px": [0, 0, 200, 200], "id": "a", "preview": false}),
        )
        .await;
    let b = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame(),
                   "region_px": [200, 0, 200, 200], "id": "b", "preview": false}),
        )
        .await;
    near(a["mm_per_px"].as_f64().unwrap(), 0.5, 1e-9, "escala de A");
    near(b["mm_per_px"].as_f64().unwrap(), 0.5, 1e-9, "escala de B");
    // x = 10 + px * 0.5; y = 20 + (200 - py) * 0.5.
    let (ba, bb) = (bbox(&a["bbox_mm"]), bbox(&b["bbox_mm"]));
    for (got, want, what) in [
        (ba[0], 30.0, "A x0"),
        (ba[2], 70.0, "A x1"),
        (ba[1], 60.0, "A y0"),
        (ba[3], 100.0, "A y1"),
        (bb[0], 150.0, "B x0"),
        (bb[2], 190.0, "B x1"),
        (bb[1], 40.0, "B y0"),
        (bb[3], 90.0, "B y1"),
    ] {
        near(got, want, 0.6, what);
    }
}

#[tokio::test]
async fn framed_levels_stencil_and_whole_image_share_one_scale() {
    let dir = TempDir::new("r4-frame2");
    std::fs::write(dir.join("blocks.png"), two_blocks()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let whole = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame(),
                   "id": "all", "preview": false}),
        )
        .await;
    // La imagen entera: las dos formas, de A (x0 = 30) a B (x1 = 190).
    let w = bbox(&whole["bbox_mm"]);
    near(w[0], 30.0, 0.6, "x0");
    near(w[2], 190.0, 0.6, "x1");
    // Con levels y plantilla la hoja sale alrededor de la caja de las formas, en su sitio.
    let st = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame(),
                   "levels": [0.5], "stencil": {"margin_mm": 4}, "id": "st", "preview": false}),
        )
        .await;
    near(st["mm_per_px"].as_f64().unwrap(), 0.5, 1e-9, "escala");
    let s = bbox(&st["bbox_mm"]);
    near(s[0], 26.0, 0.8, "hoja x0");
    near(s[2], 194.0, 0.8, "hoja x1");
    // El centro de línea cae en el mismo marco.
    let line = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame(),
                   "mode": "centerline", "invert": true, "region_px": [0, 0, 200, 200],
                   "id": "cl", "preview": false}),
        )
        .await;
    near(
        line["mm_per_px"].as_f64().unwrap(),
        0.5,
        1e-9,
        "escala del centro",
    );
}

#[tokio::test]
async fn image_frame_replaces_size_and_position() {
    let dir = TempDir::new("r4-frame3");
    std::fs::write(dir.join("blocks.png"), two_blocks()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    for extra in [
        json!({"width_mm": 50}),
        json!({"height_mm": 50}),
        json!({"at": [1, 2]}),
    ] {
        let mut args = json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame()});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let msg = c.err("tlaku_trace_image", args).await;
        assert!(msg.contains("image_frame_mm"), "{msg}");
    }
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png",
                   "image_frame_mm": {"x": 0, "y": 0, "width": -3}}),
        )
        .await;
    assert!(msg.contains("image_frame_mm"), "{msg}");
    // Sin el marco, el comportamiento de siempre: la forma mide lo pedido y va en `at`.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "blocks.png", "width_mm": 100, "at": [5, 5], "preview": false}),
        )
        .await;
    let b = bbox(&r["bbox_mm"]);
    near(b[0], 5.0, 1e-6, "x0");
    near(b[2] - b[0], 100.0, 1e-6, "ancho");
}

// ------------------------------------------------------------------ 2. elipses

/// 300 x 200 px: dos cuadrados negros de 60 px, uno en (30..90, 70..130) y otro en (210..270, 70..130).
fn two_squares() -> Vec<u8> {
    gray_png(image::GrayImage::from_fn(300, 200, |x, y| {
        let inside = (70..130).contains(&y) && ((30..90).contains(&x) || (210..270).contains(&x));
        image::Luma([if inside { 0 } else { 255 }])
    }))
}

#[tokio::test]
async fn trace_can_keep_only_what_is_inside_an_ellipse() {
    let dir = TempDir::new("r4-ellipse");
    std::fs::write(dir.join("sq.png"), two_squares()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "sq.png", "image_frame_mm": {"x": 0, "y": 0, "width": 300},
                   "region_ellipse_px": [60, 100, 60, 60], "preview": false}),
        )
        .await;
    assert_eq!(r["shapes"], json!(1), "{r}");
    // Solo el cuadrado de la izquierda (x 30..90 px = 30..90 mm a 1 mm/px).
    let b = bbox(&r["bbox_mm"]);
    near(b[0], 30.0, 1.0, "x0");
    near(b[2], 90.0, 1.0, "x1");
    // Una elipse que corta el cuadrado le quita las esquinas.
    let cut = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "sq.png", "image_frame_mm": {"x": 0, "y": 0, "width": 300},
                   "region_ellipse_px": [60, 100, 33, 33], "id": "small", "preview": false}),
        )
        .await;
    assert_eq!(cut["shapes"], json!(1), "{cut}");
    let m = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": ["small"], "estimate_time": false}),
        )
        .await;
    let a = m["objects"][0]["area_mm2"].as_f64().unwrap();
    // Círculo de 33 de radio dentro de un cuadrado de 60 de lado: el círculo (3421 mm2) menos
    // los cuatro segmentos que sobresalen (55,5 mm2 cada uno).
    near(
        a,
        3421.2 - 4.0 * 55.5,
        100.0,
        "área del círculo cortado por el cuadrado",
    );
    for (arg, name) in [
        (
            json!({"region_ellipse_px": [1, 1, 0, 5]}),
            "region_ellipse_px",
        ),
        (
            json!({"region_ellipse_px": [1, 1, 5, 5], "region_px": [0, 0, 10, 10]}),
            "only one",
        ),
    ] {
        let mut args = json!({"doc_id": doc, "path": "sq.png", "width_mm": 50});
        args.as_object_mut()
            .unwrap()
            .extend(arg.as_object().unwrap().clone());
        let msg = c.err("tlaku_trace_image", args).await;
        assert!(msg.contains(name), "{msg}");
    }
}

#[tokio::test]
async fn compare_counts_only_inside_the_mask_ellipse() {
    let dir = TempDir::new("r4-cmp-ellipse");
    std::fs::write(dir.join("sq.png"), two_squares()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "add_shape", "id": "r", "shape": "rect",
               "w_mm": 60, "h_mm": 60, "at": [30, 70]}]}),
    )
    .await;
    let whole = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "sq.png", "threshold": 0.5, "invert": false}),
        )
        .await;
    assert!(whole["iou"].as_f64().unwrap() < 0.7, "{whole}");
    let part = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "sq.png", "mask_ellipse_px": [60, 100, 50, 50]}),
        )
        .await;
    assert!(part["iou"].as_f64().unwrap() > 0.9, "{part}");
    let msg = c
        .err(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "sq.png", "mask_ellipse_px": [60, 100, -1, 50]}),
        )
        .await;
    assert!(msg.contains("mask_ellipse_px"), "{msg}");
}

// ------------------------------------------------------------------ 3. comparación

/// Tres tonos: disco de luminancia 60 dentro de un anillo de 140, sobre blanco (300 x 300 px).
fn tones3() -> Vec<u8> {
    gray_png(image::GrayImage::from_fn(300, 300, |x, y| {
        let d = (f64::from(x) - 150.0).hypot(f64::from(y) - 150.0);
        image::Luma([if d < 50.0 {
            60
        } else if d < 100.0 {
            140
        } else {
            255
        }])
    }))
}

#[tokio::test]
async fn compare_reuses_the_threshold_of_the_trace_and_says_so() {
    let dir = TempDir::new("r4-memo");
    std::fs::write(dir.join("t.png"), tones3()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Se calca el anillo y el disco (umbral 0,7 = luminancia 178) en la capa «Fig».
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "t.png", "width_mm": 100, "threshold": 0.7,
               "layer": "Fig", "preview": false}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png"}),
        )
        .await;
    assert!(r["iou"].as_f64().unwrap() > 0.95, "{r}");
    near(r["threshold"].as_f64().unwrap(), 0.7, 1e-9, "umbral");
    let from = r["threshold_from"].as_str().unwrap();
    assert!(from.contains("trace of layer 'Fig'"), "{from}");
    // Lo que se pide a mano manda.
    let given = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png", "threshold": 0.3}),
        )
        .await;
    assert_eq!(given["threshold_from"], json!("given"), "{given}");
    assert!(
        given["iou"].as_f64().unwrap() < r["iou"].as_f64().unwrap(),
        "{given}"
    );
    // Un diseño que no viene de un calco: se dice que es el sugerido.
    let other = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": other, "ops": [{"op": "add_shape", "id": "d", "shape": "circle", "d_mm": 60}]}),
    )
    .await;
    let s = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": other, "path": "t.png"}),
        )
        .await;
    assert!(
        s["threshold_from"].as_str().unwrap().contains("suggested"),
        "{s}"
    );
}

#[tokio::test]
async fn compare_a_whole_band_layer_with_its_own_tones() {
    let dir = TempDir::new("r4-band");
    std::fs::write(dir.join("t.png"), tones3()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Dos bandas, una por capa: el disco (0 a 0,3) y el anillo (0,3 a 0,7).
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "t.png", "width_mm": 100, "levels": [0.3, 0.7],
               "layers": ["Core", "Ring"], "preview": false}),
    )
    .await;
    // Capa entera, sin dar ids ni umbral: el anillo se compara con su banda, no con un umbral.
    let ring = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png", "on_layers": ["Ring"]}),
        )
        .await;
    assert!(ring["iou"].as_f64().unwrap() > 0.9, "{ring}");
    near(ring["band"][0].as_f64().unwrap(), 0.3, 1e-9, "banda desde");
    near(ring["band"][1].as_f64().unwrap(), 0.7, 1e-9, "banda hasta");
    // Varias capas con bandas distintas: no se mezcla; se avisa y se usa el sugerido.
    let both = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png", "on_layers": ["Core", "Ring"]}),
        )
        .await;
    assert!(both["band"].is_null(), "{both}");
    let warns = both["warnings"].to_string();
    assert!(warns.contains("different settings"), "{warns}");
    // Capa que no existe.
    let msg = c
        .err(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png", "on_layers": ["Nope"]}),
        )
        .await;
    assert!(msg.contains("Nope") || msg.contains("layer"), "{msg}");
}

#[tokio::test]
async fn a_stencil_is_compared_by_its_cut_outs_not_by_its_frame() {
    let dir = TempDir::new("r4-stencil");
    std::fs::write(dir.join("t.png"), tones3()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "t.png", "width_mm": 100, "levels": [0.3],
               "stencil": {"margin_mm": 8}, "layers": ["Plantilla"], "preview": false}),
    )
    .await;
    // Sin tocar nada: la capa se trazó como plantilla, el marco de 8 mm no cuenta.
    let auto = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png", "on_layers": ["Plantilla"]}),
        )
        .await;
    assert_eq!(auto["stencil"], json!(true), "{auto}");
    assert!(auto["iou"].as_f64().unwrap() > 0.9, "{auto}");
    // Forzando que no es plantilla, la hoja entera (menos el hueco) se toma como forma: engaña.
    let naive = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "t.png", "on_layers": ["Plantilla"], "stencil": false}),
        )
        .await;
    assert!(naive["iou"].as_f64().unwrap() < 0.6, "{naive}");
}

#[tokio::test]
async fn compare_places_a_framed_trace_by_its_frame_and_region() {
    let dir = TempDir::new("r4-frame-cmp");
    std::fs::write(dir.join("blocks.png"), two_blocks()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "blocks.png", "image_frame_mm": frame(),
               "region_px": [200, 0, 200, 200], "layer": "B", "preview": false}),
    )
    .await;
    // Solo B está en el diseño; la referencia lleva A y B, pero se repite la región del calco.
    let r = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "blocks.png"}),
        )
        .await;
    assert_eq!(r["alignment"]["mode"], json!("frame"), "{r}");
    assert!(r["iou"].as_f64().unwrap() > 0.9, "{r}");
    // Con una región propia, la del calco no se aplica: A queda como lo que falta.
    let own = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "blocks.png", "reference_crop_px": [0, 0, 400, 200]}),
        )
        .await;
    assert!(own["iou"].as_f64().unwrap() < 0.7, "{own}");
}

// ------------------------------------------------------------------ 4. inspect_image

/// Escudo plano: campo azul y anillos de colores lisos con los bordes suavizados (400 x 400 px).
fn emblem() -> Vec<u8> {
    const RINGS: [(f64, [u8; 3]); 5] = [
        (170.0, [200, 30, 40]),
        (130.0, [240, 240, 235]),
        (95.0, [30, 60, 160]),
        (60.0, [235, 190, 40]),
        (25.0, [40, 40, 40]),
    ];
    png_of(image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(
        400,
        400,
        |x, y| {
            let d = (f64::from(x) - 200.0).hypot(f64::from(y) - 200.0);
            let mut col = [30.0, 60.0, 160.0];
            for (r, c) in RINGS {
                let t = ((r + 1.0 - d) / 2.0).clamp(0.0, 1.0);
                for i in 0..3 {
                    col[i] = col[i] * (1.0 - t) + f64::from(c[i]) * t;
                }
            }
            image::Rgb(col.map(|v| v.round() as u8))
        },
    )))
}

#[tokio::test]
async fn inspect_image_does_not_call_a_flat_emblem_a_photo() {
    let dir = TempDir::new("r4-emblem");
    std::fs::write(dir.join("escudo.png"), emblem()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let r = c
        .ok("tlaku_inspect_image", json!({"path": "escudo.png"}))
        .await;
    let text = r.to_string();
    assert!(!text.contains("\"photo\""), "{text}");
    assert!(text.contains("Flat-color"), "{text}");
}
