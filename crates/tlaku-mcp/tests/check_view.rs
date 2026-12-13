//! Ronda 4 (D): `check_design` con objetos pesados (copia simplificada), avisos agrupados y
//! `allow`, hojas del acomodo, y la vista previa con filtro de capas y tramado.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};
use std::time::Instant;

fn issues<'a>(report: &'a Value, code: &str) -> Vec<&'a Value> {
    report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == code)
        .collect()
}

fn limitations(report: &Value) -> String {
    report["limitations"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

async fn open_with(c: &mut Client, ops: Value, bed: [u32; 2]) -> String {
    let r = c.ok("tlaku_open_document", json!({"bed_mm": bed})).await;
    let doc = r["doc_id"].as_str().unwrap().to_string();
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    doc
}

// ------------------------------------------------------------------ objetos pesados

/// Hueso de 30 x 10 mm con un cuello de 1 mm (más angosto que el mínimo), con cada tramo partido
/// en `m` y un rizado de 0,004 mm: miles de puntos que una copia simplificada alisa.
fn jagged_dogbone(m: usize) -> String {
    let corners = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 4.5),
        (20.0, 4.5),
        (20.0, 0.0),
        (30.0, 0.0),
        (30.0, 10.0),
        (20.0, 10.0),
        (20.0, 5.5),
        (10.0, 5.5),
        (10.0, 10.0),
        (0.0, 10.0),
    ];
    let mut d = String::new();
    for (k, &(x0, y0)) in corners.iter().enumerate() {
        let (x1, y1) = corners[(k + 1) % corners.len()];
        for i in 0..m {
            let f = i as f64 / m as f64;
            let jig = if i % 2 == 1 { 0.004 } else { 0.0 };
            let (x, y) = (x0 + (x1 - x0) * f + jig, y0 + (y1 - y0) * f + jig);
            d.push_str(&format!(
                "{}{x:.4} {y:.4} ",
                if k == 0 && i == 0 { "M" } else { "L" }
            ));
        }
    }
    d.push('Z');
    d
}

/// Un ocho (lemniscata de Gerono) con `n` puntos: se cruza una vez en el centro.
fn figure_eight(n: usize) -> String {
    let mut d = String::new();
    for i in 0..n {
        let t = std::f64::consts::TAU * i as f64 / n as f64;
        let (x, y) = (20.0 * t.sin() + 20.0, 10.0 * t.sin() * t.cos() + 10.0);
        d.push_str(&format!("{}{x:.4} {y:.4} ", if i == 0 { "M" } else { "L" }));
    }
    d.push('Z');
    d
}

#[tokio::test]
async fn heavy_objects_are_checked_on_a_simplified_copy_not_skipped() {
    // Un SVG con dos trazados enormes (1 unidad = 1 mm): el hueso de cuello angosto y el ocho.
    let dir = TempDir::new("check-heavy");
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200mm\" height=\"100mm\" viewBox=\"0 0 200 100\">\
         <path id=\"tira\" d=\"{}\" fill=\"none\" stroke=\"#000\" transform=\"translate(10 10)\"/>\
         <path id=\"ocho\" d=\"{}\" fill=\"none\" stroke=\"#000\" transform=\"translate(10 50)\"/></svg>",
        jagged_dogbone(1_500),
        figure_eight(60_000)
    );
    std::fs::write(dir.join("pesado.svg"), svg).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let imp = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "pesado.svg", "layer": "Corte", "one_object_per_element": true}),
        )
        .await;
    let id_of = |name: &str| -> String {
        imp["names"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(_, v)| *v == name)
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| panic!("sin objeto {name}: {imp}"))
    };
    let (tira, ocho) = (id_of("tira"), id_of("ocho"));
    let t = Instant::now();
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "material_thickness_mm": 3}),
        )
        .await;
    let secs = t.elapsed().as_secs_f64();
    eprintln!("check_design de ~120 000 puntos: {secs:.2} s");
    assert!(secs < 30.0, "tardó {secs} s");

    let necks = issues(&rep, "narrow_neck");
    assert!(
        necks.iter().any(|i| i["objects"] == json!([tira])),
        "la tira angosta se mide aunque pese: {rep}"
    );
    let cross = issues(&rep, "self_intersection");
    assert!(
        cross.iter().any(|i| i["objects"] == json!([ocho])),
        "el cruce del ocho se halla: {rep}"
    );
    // Y se dice que se revisó simplificado.
    let lim = limitations(&rep);
    assert!(lim.contains("simplified copy"), "{lim}");
    assert!(!lim.contains("was skipped (limit"), "{lim}");
}

/// Disco de radio 40 mm cuyo borde tiene `n` puntos con un ruido pseudoaleatorio de hasta 0,12 mm
/// (como un calco de una foto), más un agujero de 1,5 mm de ancho pegado al borde exterior que deja
/// una pared de 0,8 mm.
fn noisy_disc(n: usize) -> String {
    let mut seed = 12345u64;
    let mut rnd = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as f64 / (1u64 << 31) as f64) - 0.5
    };
    let mut d = String::new();
    for i in 0..n {
        let t = std::f64::consts::TAU * i as f64 / n as f64;
        let r = 40.0 + 0.24 * rnd();
        d.push_str(&format!(
            "{}{:.4} {:.4} ",
            if i == 0 { "M" } else { "L" },
            r * t.cos(),
            r * t.sin()
        ));
    }
    d.push('Z');
    // Agujero de 1,7 mm de ancho a unos 0,8 mm de la orilla: una pared más fina que el material.
    d.push_str(" M39.2 -3 L39.2 3 L37.5 3 L37.5 -3 Z");
    d
}

#[tokio::test]
async fn the_heaviest_noisy_object_stays_within_a_few_seconds() {
    let dir = TempDir::new("check-noisy");
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200mm\" height=\"200mm\" viewBox=\"0 0 200 200\">\
         <path id=\"disco\" d=\"{}\" fill=\"none\" stroke=\"#000\" transform=\"translate(100 100)\"/></svg>",
        noisy_disc(if cfg!(debug_assertions) {
            60_000
        } else {
            200_000
        })
    );
    std::fs::write(dir.join("ruido.svg"), svg).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_import_design",
        json!({"doc_id": doc, "path": "ruido.svg", "layer": "Corte"}),
    )
    .await;
    let t = Instant::now();
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "material_thickness_mm": 1}),
        )
        .await;
    let secs = t.elapsed().as_secs_f64();
    eprintln!("check_design de un disco ruidoso de 200 000 puntos: {secs:.2} s");
    assert!(secs < 30.0, "tardó {secs} s");
    let lim = limitations(&rep);
    // O se midió sobre una copia simplificada, o se dice por qué no; nunca en silencio.
    assert!(
        lim.contains("simplified copy") || lim.contains("still too heavy"),
        "{lim}"
    );
    assert!(
        !issues(&rep, "narrow_neck").is_empty() || lim.contains("still too heavy"),
        "{rep}"
    );
}

// ------------------------------------------------------------------ avisos agrupados

/// Rompecabezas de 4 x 4 cuadros de 10 mm, cada uno su objeto, que se tocan.
fn puzzle() -> Value {
    let mut ops = Vec::new();
    for r in 0..4 {
        for col in 0..4 {
            ops.push(json!({
                "op": "add_shape", "id": format!("p{r}{col}"), "shape": "rect",
                "w_mm": 10, "h_mm": 10, "at": [10 + col * 10, 10 + r * 10]
            }));
        }
    }
    Value::Array(ops)
}

#[tokio::test]
async fn repeated_shared_edges_come_as_one_entry_and_allow_silences_them() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(&mut c, puzzle(), [100, 100]).await;

    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let shared = issues(&rep, "shared_edge");
    assert_eq!(shared.len(), 1, "un solo aviso agrupado: {rep}");
    let g = shared[0];
    let n = g["count"].as_u64().unwrap();
    assert!(n >= 3, "{g}");
    assert!(g["total_mm"].as_f64().unwrap() > 0.0, "{g}");
    assert!(g["objects"].as_array().unwrap().len() <= 5, "{g}");
    assert!(g["message"].as_str().unwrap().contains("in total"), "{g}");
    // El conteo de avisos es el de los problemas reales.
    assert_eq!(rep["warnings"].as_u64().unwrap(), n, "{rep}");

    // Con `expand` salen uno por pieza.
    let full = c
        .ok("tlaku_check_design", json!({"doc_id": doc, "expand": true}))
        .await;
    let each = issues(&full, "shared_edge");
    assert_eq!(each.len() as u64, n, "{full}");
    assert!(each.iter().all(|i| i.get("count").is_none()));

    // Declarado esperable: ya no es un problema y queda anotado.
    let quiet = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "allow": ["shared_edge"]}),
        )
        .await;
    assert!(issues(&quiet, "shared_edge").is_empty(), "{quiet}");
    assert_eq!(quiet["warnings"], 0, "{quiet}");
    assert!(limitations(&quiet).contains("allow"), "{quiet}");

    let bad = c
        .err(
            "tlaku_check_design",
            json!({"doc_id": doc, "allow": ["nope"]}),
        )
        .await;
    assert!(bad.contains("unknown issue code"), "{bad}");
}

#[tokio::test]
async fn grouped_duplicates_merge_their_delete_fix() {
    let mut c = Client::start(&[]).await;
    let mut ops = Vec::new();
    for k in 0..4 {
        ops.push(
            json!({"op": "add_shape", "id": format!("a{k}"), "shape": "rect",
                        "w_mm": 10, "h_mm": 10, "at": [10 + k * 20, 10]}),
        );
        ops.push(
            json!({"op": "add_shape", "id": format!("b{k}"), "shape": "rect",
                        "w_mm": 10, "h_mm": 10, "at": [10 + k * 20, 10]}),
        );
    }
    let doc = open_with(&mut c, Value::Array(ops), [200, 100]).await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let dup = issues(&rep, "duplicate");
    assert_eq!(dup.len(), 1, "{rep}");
    assert_eq!(dup[0]["count"], 4);
    assert_eq!(dup[0]["fix_op"]["op"], "delete");
    assert_eq!(dup[0]["fix_op"]["ids"], json!(["b0", "b1", "b2", "b3"]));
    assert_eq!(rep["errors"], 4);
}

// ------------------------------------------------------------------ varias hojas

#[tokio::test]
async fn outside_bed_understands_the_sheets_of_arrange() {
    let dir = TempDir::new("check-sheets");
    let mut c = Client::start(&[dir.path()]).await;
    // Cama de 100 x 100; hojas de 90 x 90; tres piezas de 80 x 80: una por hoja.
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 80, "h_mm": 80, "at": [0, 0]},
            {"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 80, "h_mm": 80, "at": [0, 0]},
            {"op": "add_shape", "id": "c", "shape": "rect", "w_mm": 80, "h_mm": 80, "at": [0, 0]}
        ]),
        [100, 100],
    )
    .await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": doc, "sheet_mm": [90, 90], "max_sheets": 5, "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["sheets_used"], 3, "{r}");

    // Las hojas 2 y 3 quedan a la derecha de la cama, pero el chequeo las entiende.
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(issues(&rep, "outside_bed").is_empty(), "{rep}");
    assert_eq!(rep["ok"], true, "{rep}");

    // Una pieza que se sale de SU hoja sí se marca, y el mensaje nombra la hoja.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "transform", "ids": ["c"], "move_mm": [15, 0]}
        ]}),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let out = issues(&rep, "outside_bed");
    assert_eq!(out.len(), 1, "{rep}");
    assert!(
        out[0]["message"].as_str().unwrap().contains("sheet"),
        "{out:?}"
    );

    // Las hojas se guardan en el archivo: al reabrirlo, `check_design` las usa sin `sheet_mm`
    // (ver también `round5_bed.rs`).
    let file = dir.join("hojas.tlaku");
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "transform", "ids": ["c"], "move_mm": [-15, 0]}
        ]}),
    )
    .await;
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "hojas.tlaku"}),
    )
    .await;
    assert!(file.exists());
    let again = c
        .ok(
            "tlaku_open_document",
            json!({"path": "hojas.tlaku", "bed_mm": [100, 100]}),
        )
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let rep = c.ok("tlaku_check_design", json!({"doc_id": again})).await;
    assert!(issues(&rep, "outside_bed").is_empty(), "{rep}");
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": again, "sheet_mm": [90, 90]}),
        )
        .await;
    assert!(issues(&rep, "outside_bed").is_empty(), "{rep}");
}

// ------------------------------------------------------------------ vista previa

fn gradient_png() -> Vec<u8> {
    let img = image::GrayImage::from_fn(100, 100, |x, _| image::Luma([(x * 255 / 99) as u8]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

#[tokio::test]
async fn render_can_show_one_layer_alone() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "corte", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [10, 10], "layer": "Corte"},
            {"op": "add_shape", "id": "marca", "shape": "circle", "d_mm": 10, "at": [150, 50], "layer": "Grabado"}
        ]),
        [200, 100],
    )
    .await;
    let all = c.ok("tlaku_render_view", json!({"doc_id": doc})).await;
    assert_eq!(all["objects_visible"], 2, "{all}");
    let one = c
        .ok(
            "tlaku_render_view",
            json!({"doc_id": doc, "layers": ["grabado"]}),
        )
        .await;
    assert_eq!(one["objects_visible"], 1, "{one}");
    let names: Vec<&str> = one["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Grabado"], "{one}");
    // La vista se ajusta a esa capa (el círculo en x 145..155), no a todo el diseño.
    assert!(one["view_mm"][0].as_f64().unwrap() > 100.0, "{one}");

    let err = c
        .err(
            "tlaku_render_view",
            json!({"doc_id": doc, "layers": ["nada"]}),
        )
        .await;
    assert!(
        err.contains("Unknown layer") && err.contains("Corte"),
        "{err}"
    );
}

#[tokio::test]
async fn render_draws_the_real_dithering_of_image_layers() {
    let dir = TempDir::new("render-dither");
    std::fs::write(dir.join("grad.png"), gradient_png()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let imp = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "grad.png", "width_mm": 50, "at": [0, 0]}),
        )
        .await;
    let layer = imp["layer"].as_str().unwrap().to_string();
    // El tramado de la capa (Stucki por omisión) a un intervalo que el PNG sí resuelve.
    c.ok(
        "tlaku_set_layer",
        json!({"doc_id": doc, "layer": layer, "image": {"mode": "stucki", "interval_mm": 0.5}}),
    )
    .await;
    let base = json!({"doc_id": doc, "grid": false, "max_px": 200, "region_mm": [0, 0, 50, 50]});
    let grays = |v: &Value| -> (usize, usize) {
        let img = image::open(v["png_path"].as_str().unwrap())
            .unwrap()
            .to_rgba8();
        // Solo el interior, lejos del borde del recuadro.
        let (mut bw, mut mid) = (0, 0);
        for y in 20..180 {
            for x in 20..180 {
                match img.get_pixel(x, y).0[0] {
                    0..=10 | 245..=255 => bw += 1,
                    _ => mid += 1,
                }
            }
        }
        (bw, mid)
    };
    let dithered = c.ok("tlaku_render_view", base.clone()).await;
    let (bw, mid) = grays(&dithered);
    assert!(mid * 20 < bw, "puntos blancos y negros: {bw} vs {mid}");
    // Con `dither_preview: false`, grises suaves como antes.
    let mut soft = base.clone();
    soft["dither_preview"] = json!(false);
    let soft = c.ok("tlaku_render_view", soft).await;
    let (bw, mid) = grays(&soft);
    assert!(mid > bw, "grises: {bw} vs {mid}");
}
