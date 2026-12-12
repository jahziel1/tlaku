//! Ronda 4, etapa B: `tlaku_segment_image` (regiones de color, vista previa y máscaras para arte
//! en capas). Imágenes sintéticas, sin red.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};
use std::io::Cursor;

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

fn png_of(img: image::RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// Ruido determinista de ±`amp` por canal.
fn noise(x: u32, y: u32, c: u32, amp: i32) -> i32 {
    let mut h = x
        .wrapping_mul(73_856_093)
        .wrapping_add(y.wrapping_mul(19_349_663))
        .wrapping_add(c.wrapping_mul(83_492_791));
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h % (2 * amp as u32 + 1)) as i32 - amp
}

/// 240 x 200 px en cuatro bandas de 50 filas, con ruido: cielo azul, montaña gris, bosque verde y
/// suelo café.
fn bands() -> Vec<u8> {
    let base = [
        [110, 170, 230],
        [125, 125, 130],
        [40, 110, 50],
        [120, 80, 50],
    ];
    png_of(image::RgbImage::from_fn(240, 200, |x, y| {
        let b = base[(y / 50) as usize];
        image::Rgb([0, 1, 2].map(|c| (b[c as usize] + noise(x, y, c, 14)).clamp(0, 255) as u8))
    }))
}

fn mask_spec() -> Value {
    json!([
        {"name": "sky", "clusters": [1]},
        {"name": "mountain", "clusters": [2]},
        {"name": "forest", "clusters": [3]},
        {"name": "ground", "clusters": [4]},
    ])
}

fn black_share(path: &std::path::Path) -> (f64, u32, u32) {
    let img = image::open(path).unwrap().to_luma8();
    let (w, h) = img.dimensions();
    let black = img.pixels().filter(|p| p.0[0] < 128).count();
    // Solo blanco y negro.
    assert!(img.pixels().all(|p| p.0[0] == 0 || p.0[0] == 255));
    (black as f64 * 100.0 / f64::from(w * h), w, h)
}

#[tokio::test]
async fn four_bands_become_four_groups_from_the_top_down() {
    let dir = TempDir::new("seg-bands");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let r = c
        .call(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4}),
        )
        .await;
    assert!(!r.is_error(), "{}", r.text());
    // Texto, imagen y enlace al archivo.
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);
    let v = r.structured().clone();
    assert_eq!(v["size_px"], json!([240, 200]));
    let groups = v["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 4, "{v}");
    let expect = [
        ([110.0, 170.0, 230.0], 0.0),
        ([125.0, 125.0, 130.0], 50.0),
        ([40.0, 110.0, 50.0], 100.0),
        ([120.0, 80.0, 50.0], 150.0),
    ];
    let mut last_height = f64::MAX;
    for (i, (g, (color, y0))) in groups.iter().zip(expect).enumerate() {
        assert_eq!(g["id"], i + 1);
        near(g["area_pct"].as_f64().unwrap(), 25.0, 1.0, "área");
        let hex = g["color"].as_str().unwrap();
        for ch in 0..3 {
            let got = f64::from(u8::from_str_radix(&hex[1 + 2 * ch..3 + 2 * ch], 16).unwrap());
            near(got, color[ch], 6.0, "color medio");
        }
        let bb: Vec<f64> = g["bbox_px"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_f64().unwrap())
            .collect();
        near(bb[0], 0.0, 0.5, "x");
        near(bb[1], y0, 1.5, "y de la caja");
        near(bb[2], 240.0, 0.5, "ancho");
        near(bb[3], 50.0, 3.0, "alto");
        let height = g["mean_height_pct"].as_f64().unwrap();
        assert!(height < last_height, "las alturas deben bajar: {v}");
        last_height = height;
    }
    near(
        groups[0]["mean_height_pct"].as_f64().unwrap(),
        87.5,
        1.0,
        "altura",
    );
    // La vista previa se escribió y es una imagen válida.
    let p = v["preview_png_path"].as_str().unwrap();
    assert!(p.ends_with("p.tlaku-segments.png"), "{p}");
    let preview = image::open(p).unwrap();
    assert!(preview.width() >= 240);
}

#[tokio::test]
async fn two_runs_give_the_same_groups_and_the_same_masks() {
    let dir = TempDir::new("seg-det");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let args = json!({"path": "p.png", "clusters": 5, "y_weight": 0.3, "write_masks": mask_spec()});
    let a = c.ok("tlaku_segment_image", args.clone()).await;
    let bytes_a = std::fs::read(dir.join("p.tlaku-mask-forest.png")).unwrap();
    let b = c.ok("tlaku_segment_image", args).await;
    let bytes_b = std::fs::read(dir.join("p.tlaku-mask-forest.png")).unwrap();
    assert_eq!(a, b);
    assert_eq!(bytes_a, bytes_b);
    // Una segunda conexión (otro proceso lógico) también.
    let mut c2 = Client::start(&[dir.path()]).await;
    let first = c2
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4}),
        )
        .await;
    let second = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4}),
        )
        .await;
    assert_eq!(first["groups"], second["groups"]);
}

#[tokio::test]
async fn masks_have_the_size_of_the_image_and_the_stacked_ones_are_cumulative() {
    let dir = TempDir::new("seg-masks");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;

    // Sin acumular: cada máscara es solo su banda.
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4, "write_masks": mask_spec()}),
        )
        .await;
    // Con máscaras no se pide la vista previa por omisión.
    assert!(v.get("preview_png_path").is_none(), "{v}");
    let masks = v["masks"].as_array().unwrap();
    assert_eq!(masks.len(), 4);
    for (m, name) in masks.iter().zip(["sky", "mountain", "forest", "ground"]) {
        assert_eq!(m["name"], name);
        let path = dir.join(&format!("p.tlaku-mask-{name}.png"));
        // Se comparan rutas canónicas: en Windows `canonicalize` agrega el prefijo `\\?\`.
        let got = std::path::Path::new(m["path"].as_str().unwrap()).canonicalize();
        assert_eq!(got.unwrap(), path.canonicalize().unwrap());
        let (pct, w, h) = black_share(&path);
        assert_eq!((w, h), (240, 200));
        near(pct, 25.0, 1.0, "banda sola");
        near(m["black_pct"].as_f64().unwrap(), pct, 0.2, "black_pct");
    }
    // La máscara del cielo es negra solo arriba.
    let sky = image::open(dir.join("p.tlaku-mask-sky.png"))
        .unwrap()
        .to_luma8();
    assert_eq!(sky.get_pixel(120, 10).0[0], 0);
    assert_eq!(sky.get_pixel(120, 190).0[0], 255);

    // Acumulado: la capa n es la unión de los grupos n.. hacia el frente.
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4, "write_masks": mask_spec(), "cumulative": true}),
        )
        .await;
    let masks = v["masks"].as_array().unwrap();
    let want = [100.0, 75.0, 50.0, 25.0];
    let want_groups = [
        json!([1, 2, 3, 4]),
        json!([2, 3, 4]),
        json!([3, 4]),
        json!([4]),
    ];
    for (i, name) in ["sky", "mountain", "forest", "ground"].iter().enumerate() {
        let (pct, w, h) = black_share(&dir.join(&format!("p.tlaku-mask-{name}.png")));
        assert_eq!((w, h), (240, 200));
        near(pct, want[i], 1.0, "acumulado");
        assert_eq!(masks[i]["clusters"], want_groups[i]);
    }
    let ground = image::open(dir.join("p.tlaku-mask-ground.png"))
        .unwrap()
        .to_luma8();
    assert_eq!(
        ground.get_pixel(5, 120).0[0],
        255,
        "el bosque no está en el suelo"
    );
    assert_eq!(ground.get_pixel(5, 180).0[0], 0);
}

#[tokio::test]
async fn masks_of_a_region_have_the_size_of_the_region_and_carry_the_trace_hint() {
    let dir = TempDir::new("seg-region");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    // La región abarca el cielo y la montaña (filas 0 a 100) de las columnas 40 a 140.
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 2, "region_px": [40, 0, 100, 100],
                   "write_masks": [{"name": "up", "clusters": [1]}, {"name": "low", "clusters": [2]}],
                   "width_mm": 50, "at": [10, 20]}),
        )
        .await;
    assert_eq!(v["size_px"], json!([100, 100]));
    let (_, w, h) = black_share(&dir.join("p.tlaku-mask-up.png"));
    assert_eq!((w, h), (100, 100));
    let masks = v["masks"].as_array().unwrap();
    // 50 mm para 100 px: 0,5 mm por píxel. El cielo ocupa las 50 filas de arriba.
    assert_eq!(masks[0]["bbox_px"], json!([0, 0, 100, 50]));
    // Todas las máscaras llevan el mismo marco: el de la región entera.
    let frame = json!({"x": 10.0, "y": 20.0, "width": 50.0});
    assert_eq!(masks[0]["trace"]["image_frame_mm"], frame);
    assert_eq!(masks[1]["trace"]["image_frame_mm"], frame);
    // De punta a punta: trazar cada máscara con su marco deja cada capa en su lugar.
    let doc = c.open_empty().await;
    let mut boxes = Vec::new();
    for m in masks {
        let r = c
            .ok(
                "tlaku_trace_image",
                json!({"doc_id": doc, "path": m["path"], "preview": false,
                       "image_frame_mm": m["trace"]["image_frame_mm"]}),
            )
            .await;
        let b = r["bbox_mm"].as_array().unwrap();
        boxes.push([0, 1, 2, 3].map(|i| b[i].as_f64().unwrap()));
    }
    // 0,5 mm por píxel: el cielo (filas 0..50) va de y 45 a 70, la montaña (50..100) de 20 a 45.
    let close = |a: f64, b: f64| (a - b).abs() < 1.0;
    assert!(
        close(boxes[0][1], 45.0) && close(boxes[0][3], 70.0),
        "cielo {:?}",
        boxes[0]
    );
    assert!(
        close(boxes[1][1], 20.0) && close(boxes[1][3], 45.0),
        "montaña {:?}",
        boxes[1]
    );
    assert!(
        close(boxes[0][0], 10.0) && close(boxes[0][2], 60.0),
        "ancho {:?}",
        boxes[0]
    );
    // Las cajas de los grupos se dan en píxeles de la imagen original.
    let g = v["groups"][0]["bbox_px"].as_array().unwrap();
    assert_eq!(g[0], 40);
    assert_eq!(g[2], 100);
}

#[tokio::test]
async fn the_vertical_weight_splits_same_colored_areas_by_height() {
    let dir = TempDir::new("seg-yweight");
    // Arriba y abajo casi del mismo gris, con una franja roja en medio.
    let img = png_of(image::RgbImage::from_fn(60, 90, |_, y| {
        image::Rgb(match y {
            0..=29 => [128, 128, 128],
            30..=59 => [200, 40, 40],
            _ => [130, 130, 130],
        })
    }));
    std::fs::write(dir.join("g.png"), img).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let without = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "g.png", "clusters": 2, "preview": false}),
        )
        .await;
    // Solo color: rojo contra gris (los dos grises se juntan).
    let areas: Vec<f64> = without["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["area_pct"].as_f64().unwrap())
        .collect();
    assert!(areas.contains(&33.3) && areas.contains(&66.7), "{areas:?}");
    // Con peso vertical alto y 3 grupos, el gris de arriba y el de abajo se separan.
    let with = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "g.png", "clusters": 3, "y_weight": 1.5, "preview": false}),
        )
        .await;
    let g = with["groups"].as_array().unwrap();
    assert_eq!(g.len(), 3, "{with}");
    for (i, a) in [33.3, 33.3, 33.3].iter().enumerate() {
        near(g[i]["area_pct"].as_f64().unwrap(), *a, 0.2, "tres tercios");
    }
    assert!(without.get("preview_png_path").is_none());
}

#[tokio::test]
async fn small_islands_are_removed() {
    let dir = TempDir::new("seg-islands");
    // Dos mitades, con puntos sueltos del otro color y una isla de 4 x 4.
    let img = png_of(image::RgbImage::from_fn(100, 100, |x, y| {
        let left = x < 50;
        let speck = (x * 7 + y * 13) % 211 == 0;
        let island = (20..24).contains(&x) && (20..24).contains(&y);
        image::Rgb(if left != (speck || island) {
            [20, 20, 20]
        } else {
            [230, 230, 230]
        })
    }));
    std::fs::write(dir.join("i.png"), img).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "i.png", "clusters": 2, "smooth_px": 1, "min_region_px": 30,
                   "write_masks": [{"name": "dark", "clusters": [1]}]}),
        )
        .await;
    let g = v["groups"].as_array().unwrap();
    assert_eq!(g.len(), 2);
    near(g[0]["area_pct"].as_f64().unwrap(), 50.0, 0.5, "mitad");
    let m = image::open(dir.join("i.tlaku-mask-dark.png"))
        .unwrap()
        .to_luma8();
    // Una sola región: ningún píxel claro dentro de la mitad oscura.
    let stray = (0..100)
        .flat_map(|y| (0..40).map(move |x| (x, y)))
        .filter(|&(x, y)| m.get_pixel(x, y).0[0] != m.get_pixel(5, 50).0[0])
        .count();
    assert_eq!(stray, 0);
}

#[tokio::test]
async fn bad_requests_say_what_to_do() {
    let dir = TempDir::new("seg-errors");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let e = c
        .err(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 40}),
        )
        .await;
    assert!(e.contains("between 2 and 16"), "{e}");
    let e = c
        .err(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4, "write_masks": [{"name": "a", "clusters": [9]}]}),
        )
        .await;
    assert!(
        e.contains("group 9 does not exist") && e.contains("1 to 4"),
        "{e}"
    );
    let e = c
        .err(
            "tlaku_segment_image",
            json!({"path": "p.png", "write_masks": [{"name": "../x", "clusters": [1]}]}),
        )
        .await;
    assert!(e.contains("not valid"), "{e}");
    let e = c
        .err(
            "tlaku_segment_image",
            json!({"path": "p.png", "write_masks": [{"name": "a", "clusters": [1]}, {"name": "a", "clusters": [2]}]}),
        )
        .await;
    assert!(e.contains("Two masks"), "{e}");
    let e = c
        .err(
            "tlaku_segment_image",
            json!({"path": "p.png", "region_px": [200, 0, 100, 10]}),
        )
        .await;
    assert!(e.contains("must lie inside"), "{e}");
    let e = c
        .err("tlaku_segment_image", json!({"path": "/etc/hosts"}))
        .await;
    assert!(!e.is_empty());
}
