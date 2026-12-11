//! Ronda 2, etapa B: `tlaku_trace_image` por tonos (`levels`), región no rectangular
//! (`region_polygon_px`) y respuesta compacta con muchos objetos.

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

/// Tres franjas verticales de 120 px con luminancia 30, 120 y 200 (360 x 120 px).
fn three_tones() -> Vec<u8> {
    png_of(image::GrayImage::from_fn(360, 120, |x, _| {
        image::Luma([match x / 120 {
            0 => 30,
            1 => 120,
            _ => 200,
        }])
    }))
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

#[tokio::test]
async fn three_tones_become_three_bands_that_tile_without_overlap() {
    let dir = TempDir::new("tones-bands");
    std::fs::write(dir.join("t.png"), three_tones()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "t.png", "width_mm": 90, "at": [5, 7],
                   "levels": [0.33, 0.66], "skip_lightest": false, "preview": false}),
        )
        .await;
    let bands = r["bands"].as_array().unwrap();
    assert_eq!(bands.len(), 3, "{r}");
    // Todo junto mide lo pedido y empieza en `at`.
    let all = bbox(&r["bbox_mm"]);
    near(all[2] - all[0], 90.0, 0.2, "ancho de todo");
    near(all[0], 5.0, 0.05, "x");
    near(all[1], 7.0, 0.05, "y");
    // Cada franja es un tercio, una al lado de otra, sin huecos grandes ni encimarse.
    let mut prev_right = all[0];
    let mut total = 0.0;
    for (i, b) in bands.iter().enumerate() {
        assert_eq!(b["band"], i + 1);
        assert_eq!(b["objects"], 1, "{b}");
        let bb = bbox(&b["bbox_mm"]);
        near(bb[2] - bb[0], 30.0, 0.6, "ancho de la banda");
        assert!(
            bb[0] >= prev_right - 0.6,
            "se enciman: {bb:?} tras {prev_right}"
        );
        near(bb[0], prev_right, 0.6, "sin hueco");
        prev_right = bb[2];
        total += b["area_mm2"].as_f64().unwrap();
        // Capas distintas, nuevas.
        assert_eq!(b["layer"], format!("Tone {}", i + 1));
    }
    near(total, 90.0 * 30.0, 90.0 * 30.0 * 0.03, "áreas suman todo");
    // El orden es de oscuro a claro.
    let tones: Vec<f64> = bands
        .iter()
        .map(|b| b["tone"][0].as_f64().unwrap())
        .collect();
    assert!(tones.windows(2).all(|w| w[0] < w[1]), "{tones:?}");

    // Un solo paso de deshacer.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
}

#[tokio::test]
async fn the_lightest_band_is_left_out_by_default_and_layers_are_named() {
    let dir = TempDir::new("tones-skip");
    std::fs::write(dir.join("t.png"), three_tones()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "t.png", "width_mm": 60,
                   "levels": [0.33, 0.66], "layers": ["Oscuro", "Medio"], "id": "pz", "preview": false}),
        )
        .await;
    let bands = r["bands"].as_array().unwrap();
    assert_eq!(bands.len(), 2);
    assert_eq!(bands[0]["layer"], "Oscuro");
    assert_eq!(bands[1]["layer"], "Medio");
    assert_eq!(r["layer"], "Oscuro, Medio");
    assert_eq!(r["created"], json!(["pz_t1", "pz_t2"]));
    // La caja pedida es la de lo trazado: las dos franjas que quedaron.
    let all = bbox(&r["bbox_mm"]);
    near(all[2] - all[0], 60.0, 0.2, "ancho");
    // Las dos capas existen y tienen su objeto.
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "pz_t2"}))
        .await;
    assert_eq!(o["object"]["layer"], "Medio", "{o}");
}

#[tokio::test]
async fn cumulative_bands_include_the_darker_ones() {
    let dir = TempDir::new("tones-cum");
    std::fs::write(dir.join("t.png"), three_tones()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "t.png", "width_mm": 90, "levels": [0.33, 0.66],
                   "skip_lightest": false, "stack": "cumulative", "preview": false}),
        )
        .await;
    let w: Vec<f64> = r["bands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let bb = bbox(&b["bbox_mm"]);
            bb[2] - bb[0]
        })
        .collect();
    near(w[0], 30.0, 0.6, "banda 1");
    near(w[1], 60.0, 0.8, "banda 2 = 1 + 2");
    near(w[2], 90.0, 0.8, "banda 3 = todo");
}

#[tokio::test]
async fn concentric_rings_share_size_and_position() {
    let dir = TempDir::new("tones-rings");
    std::fs::write(dir.join("r.png"), rings()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "r.png", "width_mm": 100,
                   "levels": [0.2, 0.5, 0.8], "preview": false}),
        )
        .await;
    let bands = r["bands"].as_array().unwrap();
    // 3 bandas oscuras (luz 20, 110, 190) y la del blanco omitida.
    assert_eq!(bands.len(), 3, "{r}");
    // El disco central y los anillos: la banda exterior abarca todo el diámetro; todas centradas.
    let outer = bbox(&bands[2]["bbox_mm"]);
    near(
        outer[2] - outer[0],
        100.0,
        0.3,
        "la exterior mide lo pedido",
    );
    let (cx, cy) = ((outer[0] + outer[2]) / 2.0, (outer[1] + outer[3]) / 2.0);
    for b in bands {
        let bb = bbox(&b["bbox_mm"]);
        near((bb[0] + bb[2]) / 2.0, cx, 0.3, "centro x");
        near((bb[1] + bb[3]) / 2.0, cy, 0.3, "centro y");
    }
    // Cada banda es más ancha que la anterior (disco 50, anillos hasta 90 y 130 px).
    let widths: Vec<f64> = bands
        .iter()
        .map(|b| {
            let bb = bbox(&b["bbox_mm"]);
            bb[2] - bb[0]
        })
        .collect();
    assert!(widths[0] < widths[1] && widths[1] < widths[2], "{widths:?}");
    // Los anillos tienen hueco: el área del anillo exterior es menor que la de un disco igual.
    let disc = std::f64::consts::PI * (widths[2] / 2.0).powi(2);
    assert!(bands[2]["area_mm2"].as_f64().unwrap() < disc * 0.7);
}

#[tokio::test]
async fn a_polygon_traces_only_what_is_inside() {
    let dir = TempDir::new("tones-poly");
    // Un disco grande centrado en un lienzo de 200 x 200 px.
    std::fs::write(
        dir.join("d.png"),
        png_of(image::GrayImage::from_fn(200, 200, |x, y| {
            let d = (f64::from(x) - 100.0).hypot(f64::from(y) - 100.0);
            image::Luma([if d < 80.0 { 0 } else { 255 }])
        })),
    )
    .unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 40, "preview": false,
                   "region_polygon_px": [[0, 0], [100, 0], [100, 200], [0, 200]]}),
        )
        .await;
    // Medio disco: 80 px de ancho por 160 de alto.
    let b = bbox(&r["bbox_mm"]);
    near(b[2] - b[0], 40.0, 0.2, "ancho");
    near(b[3] - b[1], 80.0, 0.8, "alto");
    assert_eq!(r["region_px"], json!([0, 0, 100, 200]));
    assert_eq!(r["image_px"], json!([200, 200]));

    // Un triángulo: lo trazado cabe en él (la hipotenusa recorta el disco).
    let t = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 40, "preview": false, "id": "tri",
                   "region_polygon_px": [[20, 20], [180, 20], [20, 180]]}),
        )
        .await;
    let tb = bbox(&t["bbox_mm"]);
    // El triángulo mide 160 x 160 px; la forma es el disco recortado, de ancho y alto iguales.
    near(tb[2] - tb[0], 40.0, 0.2, "ancho");
    near(tb[3] - tb[1], 40.0, 1.5, "alto");

    // Con levels también respeta el polígono.
    let l = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "d.png", "width_mm": 40, "preview": false, "id": "lv",
                   "levels": [0.5], "region_polygon_px": [[0, 0], [100, 0], [100, 200], [0, 200]]}),
        )
        .await;
    let lb = bbox(&l["bbox_mm"]);
    near(lb[3] - lb[1], 80.0, 0.8, "alto con levels");
}

/// Cuadrícula de `n` x `n` discos negros pequeños sobre blanco.
fn many_dots(n: u32) -> Vec<u8> {
    let cell = 30;
    png_of(image::GrayImage::from_fn(n * cell, n * cell, |x, y| {
        let (dx, dy) = (x % cell, y % cell);
        let d = (f64::from(dx) - 15.0).hypot(f64::from(dy) - 15.0);
        image::Luma([if d < 9.0 { 0 } else { 255 }])
    }))
}

#[tokio::test]
async fn many_objects_give_the_group_and_a_short_list() {
    let dir = TempDir::new("tones-compact");
    std::fs::write(dir.join("p.png"), many_dots(6)).unwrap(); // 36 discos
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "p.png", "width_mm": 120, "preview": false}),
        )
        .await;
    assert_eq!(r["shapes"], 36);
    assert_eq!(r["created"].as_array().unwrap().len(), 20);
    assert_eq!(r["created_more"], 16);
    assert_eq!(r["group"], "trace");
    // El grupo sirve como id en apply_ops.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "transform", "ids": ["trace"], "move_mm": [10, 0]}]}),
    )
    .await;
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "trace_30"}))
        .await;
    assert!(o["object"]["bbox_mm"][0].as_f64().unwrap() > 10.0, "{o}");

    // Pocos objetos: la lista sigue completa y no hay created_more.
    std::fs::write(dir.join("q.png"), many_dots(3)).unwrap();
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "q.png", "width_mm": 60, "preview": false, "id": "q"}),
        )
        .await;
    assert_eq!(r["created"].as_array().unwrap().len(), 9);
    assert!(r.get("created_more").is_none(), "{r}");
}

#[tokio::test]
async fn bad_combinations_say_what_to_do() {
    let dir = TempDir::new("tones-errors");
    std::fs::write(dir.join("t.png"), three_tones()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let base = |extra: Value| {
        let mut v = json!({"doc_id": doc, "path": "t.png", "width_mm": 50, "preview": false});
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    };
    for (extra, needle) in [
        (
            json!({"levels": [0.5], "threshold": 0.4}),
            "replaces threshold",
        ),
        (
            json!({"levels": [0.5], "invert": true}),
            "replaces threshold",
        ),
        (json!({"levels": [0.6, 0.3]}), "must increase"),
        (json!({"levels": []}), "empty"),
        (json!({"levels": [0.5], "layer": "x"}), "layers"),
        (
            json!({"levels": [0.3, 0.6], "layers": ["a"]}),
            "one layer per band",
        ),
        (json!({"layers": ["a"]}), "only applies with levels"),
        (json!({"stack": "cumulative"}), "only applies with levels"),
        (
            json!({"region_px": [0, 0, 10, 10], "region_polygon_px": [[0, 0], [5, 0], [5, 5]]}),
            "not both",
        ),
        (json!({"region_polygon_px": [[0, 0], [5, 0]]}), "3 or more"),
        (
            json!({"region_polygon_px": [[500, 500], [600, 500], [600, 600]]}),
            "outside the image",
        ),
    ] {
        let e = c.err("tlaku_trace_image", base(extra.clone())).await;
        assert!(e.contains(needle), "{extra}: {e}");
    }
    // Nada quedó a medias.
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
}
