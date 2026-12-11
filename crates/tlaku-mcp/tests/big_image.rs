//! Imágenes grandes (se reducen en vez de rechazarse), `tlaku_import_design` y el tamaño de la
//! forma calcada (`width_mm` mide la caja de lo calcado, no la imagen con sus márgenes).

mod common;

use common::{Client, TempDir, circle_png};
use serde_json::{Value, json};
use std::io::Cursor;

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

fn bbox(v: &Value) -> [f64; 4] {
    let a = v["bbox_mm"].as_array().unwrap();
    [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())
}

/// PNG en gris de `w` x `h` px, blanco, con un rectángulo negro `[x, y, rw, rh]` (en píxeles).
fn gray_png(w: u32, h: u32, rect: Option<[u32; 4]>) -> Vec<u8> {
    let mut img = image::GrayImage::from_pixel(w, h, image::Luma([255]));
    if let Some([x, y, rw, rh]) = rect {
        for py in y..y + rh {
            for px in x..x + rw {
                img.put_pixel(px, py, image::Luma([0]));
            }
        }
    }
    let mut out = Vec::new();
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// PNG que solo trae la cabecera (declara `w` x `h` px y no tiene datos): basta para probar que
/// el servidor rechaza por el tamaño declarado sin decodificar nada.
fn header_only_png(w: u32, h: u32) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for b in data {
            crc ^= u32::from(*b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    }
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 0, 0, 0, 0]); // 8 bits, gris, sin entrelazado
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut out, b"IHDR", &ihdr);
    // Un flujo zlib vacío: el lector de la cabecera pide que haya un IDAT, no que traiga filas.
    chunk(
        &mut out,
        b"IDAT",
        &[0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

// ------------------------------------------------------------------ imágenes grandes

#[tokio::test]
async fn a_big_image_is_reduced_instead_of_refused() {
    let dir = TempDir::new("big-reduce");
    // 9000 x 400 px (más de 8192 px de ancho): el rectángulo mide 2000 x 200 px.
    std::fs::write(
        dir.join("grande.png"),
        gray_png(9000, 400, Some([2000, 100, 2000, 200])),
    )
    .unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    // inspect: el tamaño que se informa es el del archivo.
    let out = c
        .ok("tlaku_inspect_image", json!({"path": "grande.png"}))
        .await;
    assert_eq!(out["width_px"], 9000);
    assert_eq!(out["height_px"], 400);
    let [aw, ah] = [
        out["analyzed_px"][0].as_u64().unwrap(),
        out["analyzed_px"][1].as_u64().unwrap(),
    ];
    assert!(aw <= 8192 && ah < 400, "{out}");
    near(
        aw as f64 / ah as f64,
        22.5,
        0.2,
        "se conserva la proporción",
    );
    assert!(out["warnings"].to_string().contains("reduced"), "{out}");
    // trace: toda la imagen, con la forma a 90 mm de ancho.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "grande.png", "width_mm": 90, "preview": false}),
        )
        .await;
    assert_eq!(r["image_px"], json!([9000, 400]));
    assert_eq!(r["region_px"], json!([0, 0, 9000, 400]));
    assert!(r["traced_px"][0].as_u64().unwrap() <= 8192, "{r}");
    assert!(r["warnings"].to_string().contains("reduced"), "{r}");
    let b = bbox(&r);
    near(b[2] - b[0], 90.0, 0.1, "ancho de la forma");
    near(b[3] - b[1], 9.0, 0.2, "alto de la forma (2000 x 200 px)");

    // region_px sigue en píxeles del archivo original: 3000 x 300 px con el rectángulo dentro.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "grande.png", "width_mm": 40,
                   "region_px": [1500, 50, 3000, 300], "at": [5, 5], "preview": false}),
        )
        .await;
    assert_eq!(r["region_px"], json!([1500, 50, 3000, 300]));
    let b = bbox(&r);
    near(b[2] - b[0], 40.0, 0.1, "ancho");
    near(b[3] - b[1], 4.0, 0.1, "alto");
    near(b[0], 5.0, 0.01, "x");
    // El recuadro de la región (3000 px) mide 40 * 3000 / 2000 = 60 mm: 0,02 mm por píxel original.
    near(r["size_mm"][0].as_f64().unwrap(), 60.0, 0.5, "recuadro");
    near(
        r["mm_per_px"].as_f64().unwrap(),
        0.02,
        0.001,
        "mm por px original",
    );
    // Una región fuera del archivo original se rechaza con las medidas originales.
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "grande.png", "width_mm": 40, "region_px": [8000, 0, 2000, 100]}),
        )
        .await;
    assert!(msg.contains("9000 x 400"), "{msg}");

    // compare usa la misma lectura.
    let doc2 = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc2, "ops": [{"op": "add_shape", "id": "r", "shape": "rect", "w_mm": 40, "h_mm": 4, "at": [0, 0]}]}),
    )
    .await;
    let cmp = c
        .ok(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc2, "path": "grande.png"}),
        )
        .await;
    assert!(cmp["iou"].as_f64().unwrap() > 0.9, "{cmp}");
    assert!(cmp["warnings"].to_string().contains("reduced"), "{cmp}");
}

#[tokio::test]
async fn an_image_over_the_hard_ceiling_is_refused_by_its_declared_size() {
    let dir = TempDir::new("big-ceiling");
    // 20 001 px de ancho: se rechaza leyendo solo la cabecera.
    std::fs::write(dir.join("ancha.png"), header_only_png(20_001, 4)).unwrap();
    // 11 000 x 9 500 = 104,5 MP: cada lado cabe, el área no.
    std::fs::write(dir.join("pesada.png"), header_only_png(11_000, 9_500)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    for name in ["ancha.png", "pesada.png"] {
        let msg = c.err("tlaku_inspect_image", json!({"path": name})).await;
        assert!(
            msg.contains("20000 px per side") && msg.contains("100 megapixels"),
            "{msg}"
        );
        let msg = c
            .err(
                "tlaku_trace_image",
                json!({"doc_id": doc, "path": name, "width_mm": 50}),
            )
            .await;
        assert!(msg.contains("Shrink the image first"), "{msg}");
    }
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["revision"], 0);
}

#[tokio::test]
async fn import_image_does_not_refuse_a_big_raster() {
    let dir = TempDir::new("big-import");
    std::fs::write(dir.join("grande.png"), gray_png(9000, 400, None)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let out = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "grande.png", "width_mm": 90}),
        )
        .await;
    assert_eq!(out["image_px"], json!([9000, 400]));
    near(out["size_mm"][1].as_f64().unwrap(), 4.0, 1e-6, "alto");
}

// ------------------------------------------------------------------ tamaño de la forma

#[tokio::test]
async fn trace_sizes_the_shape_not_the_image() {
    let dir = TempDir::new("trace-shape");
    // El círculo ocupa el 80 % del recuadro: antes 60 mm daban ~48 mm de círculo.
    std::fs::write(dir.join("c.png"), circle_png(300, 120.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 60, "at": [10, 20]}),
        )
        .await;
    let b = bbox(&r);
    near(b[2] - b[0], 60.0, 0.1, "ancho pedido");
    near(b[0], 10.0, 0.01, "x");
    near(b[1], 20.0, 0.01, "y");
    assert_eq!(r["warnings"], json!([]));
    // Por altura también.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.png", "height_mm": 30, "at": [100, 0]}),
        )
        .await;
    let b = bbox(&r);
    near(b[3] - b[1], 30.0, 0.1, "alto pedido");
    near(b[0], 100.0, 0.01, "x");
    // El objeto creado mide lo mismo que dice la respuesta.
    let id = r["created"][0].as_str().unwrap();
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": id}))
        .await;
    near(
        o["object"]["bbox_mm"][3].as_f64().unwrap() - o["object"]["bbox_mm"][1].as_f64().unwrap(),
        30.0,
        0.1,
        "alto del objeto",
    );
}

// ------------------------------------------------------------------ importar un diseño

const TWO_COLOR_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
<rect x="0" y="0" width="40" height="20" fill="none" stroke="#ff0000" stroke-width="0.1"/>
<circle cx="20" cy="10" r="5" fill="none" stroke="#0000ff" stroke-width="0.1"/></svg>"##;

#[tokio::test]
async fn import_design_scales_places_and_uses_one_layer() {
    let dir = TempDir::new("design");
    std::fs::write(dir.join("d.svg"), TWO_COLOR_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    // Sin medida: tamaño real del archivo, una capa por color.
    let out = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "at": [10, 20]}),
        )
        .await;
    assert_eq!(out["revision"], 1);
    assert_eq!(out["scale"], 1.0);
    let b = bbox(&out);
    near(b[2] - b[0], 40.0, 0.05, "ancho real");
    near(b[3] - b[1], 20.0, 0.05, "alto real");
    near(b[0], 10.0, 0.01, "x");
    near(b[1], 20.0, 0.01, "y");
    assert_eq!(out["created"].as_array().unwrap().len(), 2, "{out}");
    assert_eq!(out["group"], "import");
    assert!(out["layers"].as_array().unwrap().len() >= 2, "{out}");

    // Un solo paso de deshacer.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);

    // Con width_mm y layer: todo a la capa y escalado proporcional.
    let out = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "at": [5, 5], "width_mm": 80,
                   "layer": "Corte", "id_prefix": "logo", "label": "Agent: logo"}),
        )
        .await;
    let b = bbox(&out);
    near(b[2] - b[0], 80.0, 0.05, "ancho pedido");
    near(b[3] - b[1], 40.0, 0.1, "alto proporcional");
    near(b[0], 5.0, 0.01, "x");
    near(b[1], 5.0, 0.01, "y");
    near(out["scale"].as_f64().unwrap(), 2.0, 0.01, "escala");
    assert_eq!(out["layers"], json!(["Corte"]));
    assert_eq!(out["group"], "logo");
    assert_eq!(out["created"], json!(["logo_1", "logo_2"]));
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    let text = list.to_string();
    assert!(text.contains("logo_1") && text.contains("Corte"), "{text}");

    // Por altura; el prefijo repetido como grupo se rechaza.
    let msg = c
        .err(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "id_prefix": "logo"}),
        )
        .await;
    assert!(msg.contains("logo"), "{msg}");
    let out = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "height_mm": 10, "layer": "Corte"}),
        )
        .await;
    let b = bbox(&out);
    near(b[3] - b[1], 10.0, 0.05, "alto pedido");
    near(b[2] - b[0], 20.0, 0.05, "ancho proporcional");
    assert_eq!(out["group"], "import");
}

#[tokio::test]
async fn import_design_validates_inputs() {
    let dir = TempDir::new("design-bad");
    let other = TempDir::new("design-bad-out");
    std::fs::write(dir.join("d.svg"), TWO_COLOR_SVG).unwrap();
    std::fs::write(dir.join("c.png"), circle_png(50, 20.0)).unwrap();
    std::fs::write(other.join("fuera.svg"), TWO_COLOR_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    // Un raster: dice qué herramientas usar.
    let msg = c
        .err(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "c.png"}),
        )
        .await;
    assert!(
        msg.contains("tlaku_import_image") && msg.contains("tlaku_trace_image"),
        "{msg}"
    );
    // Fuera de las carpetas permitidas.
    let outside = other.join("fuera.svg");
    let msg = c
        .err(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": outside.to_str().unwrap()}),
        )
        .await;
    assert!(msg.contains("allowed"), "{msg}");
    // Las dos medidas, una inválida, un documento que no existe y una revisión vieja.
    let msg = c
        .err(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "width_mm": 10, "height_mm": 10}),
        )
        .await;
    assert!(msg.contains("not both"), "{msg}");
    c.err(
        "tlaku_import_design",
        json!({"doc_id": doc, "path": "d.svg", "width_mm": -5}),
    )
    .await;
    c.err(
        "tlaku_import_design",
        json!({"doc_id": "nope", "path": "d.svg"}),
    )
    .await;
    let msg = c
        .err(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "base_revision": 7}),
        )
        .await;
    assert!(msg.to_lowercase().contains("revision"), "{msg}");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["revision"], 0);
}
