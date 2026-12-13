//! Ronda 8: `morph` conserva los bordes compartidos entre piezas vecinas (`keep_shared_edges`) y
//! `tlaku_render` numera los objetos (`label_objects`) para reconocer piezas sin nombre.

mod common;

use common::Client;
use serde_json::{Value, json};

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

/// A: cuadro de 20 mm con 5 dientes de 1 mm de ancho y 2 de largo hacia la derecha; B: el cuadro de
/// al lado con las muescas donde entran los dientes. Una apertura de radio 1 quita los dientes.
fn teeth() -> (String, String) {
    let mut a = String::from("M0 0 L20 0");
    let mut b = String::from("M40 0 L40 20 L20 20");
    for k in 0..5 {
        let y0 = 2.0 + 4.0 * f64::from(k);
        a.push_str(&format!(
            " L20 {y0} L22 {y0} L22 {} L20 {}",
            y0 + 1.0,
            y0 + 1.0
        ));
    }
    a.push_str(" L20 20 L0 20 Z");
    for k in (0..5).rev() {
        let y0 = 2.0 + 4.0 * f64::from(k);
        b.push_str(&format!(
            " L20 {} L22 {} L22 {y0} L20 {y0}",
            y0 + 1.0,
            y0 + 1.0
        ));
    }
    b.push_str(" L20 0 Z");
    (a, b)
}

/// Notas del morph y ancho de A después (con los dientes llega a x = 22).
async fn morph_teeth(c: &mut Client, keep: Option<bool>) -> (String, f64) {
    let d = c.open_empty().await;
    let (a, b) = teeth();
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": d, "ops": [
            {"op": "add_shape", "id": "A", "shape": "path", "d": a},
            {"op": "add_shape", "id": "B", "shape": "path", "d": b}]}),
    )
    .await;
    let mut op = json!({"op": "morph", "ids": ["A", "B"], "kind": "open", "radius_mm": 1});
    if let Some(k) = keep {
        op["keep_shared_edges"] = json!(k);
    }
    let rep = c
        .ok("tlaku_apply_ops", json!({"doc_id": d, "ops": [op]}))
        .await;
    let l = c
        .ok("tlaku_list_objects", json!({"doc_id": d, "limit": 10}))
        .await;
    let a = l["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "A")
        .unwrap()
        .clone();
    (notes(&rep, 0), a["bbox_mm"][2].as_f64().unwrap())
}

#[tokio::test]
async fn morph_keeps_shared_edges_between_neighbours_by_default() {
    let mut c = Client::start(&[]).await;
    // Cada pieza sola: los dientes de A desaparecen y queda un hueco junto a B.
    let (alone, x_max) = morph_teeth(&mut c, Some(false)).await;
    assert!(
        alone.contains("Neighbours moved apart") && alone.contains("A/B"),
        "{alone}"
    );
    assert!(x_max < 20.5, "{x_max}");
    // Por omisión el borde común se conserva: no hay hueco que avisar.
    let (kept, x_max) = morph_teeth(&mut c, None).await;
    assert!(!kept.contains("Neighbours"), "{kept}");
    assert!((x_max - 22.0).abs() < 0.05, "{x_max}");
}

// ------------------------------------------------------------------ objetos sin nombre

const UNNAMED_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
<path style="fill:#cccccc" d="M0 0H30V10H10V30H0Z"/>
<path style="fill:#cccccc" d="M40 0H60V20H40Z"/>
<path id="tercero" style="fill:#cccccc" d="M70 0H90V20H70Z"/>
</svg>"##;

#[tokio::test]
async fn unnamed_svg_elements_point_to_numbered_render() {
    let mut c = Client::start(&[]).await;
    let d = c.open_empty().await;
    let rep = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [{"op": "import_svg", "id": "raw", "svg": UNNAMED_SVG,
                "one_object_per_element": true}]}),
        )
        .await;
    let n = notes(&rep, 0);
    assert!(
        n.contains("2 of 3 objects have no name") && n.contains("label_objects"),
        "{n}"
    );

    let out = c
        .ok(
            "tlaku_render_view",
            json!({"doc_id": d, "grid": false, "color_by": "object", "label_objects": true}),
        )
        .await;
    let labels = out["labels"].as_array().unwrap();
    let pairs: Vec<(u64, &str)> = labels
        .iter()
        .map(|l| (l["n"].as_u64().unwrap(), l["id"].as_str().unwrap()))
        .collect();
    assert_eq!(pairs, [(1, "raw_1"), (2, "raw_2"), (3, "raw_3")], "{out}");

    // El número de la L va adentro de la L, no en el centro de su caja (que cae afuera).
    let img = image::open(out["png_path"].as_str().unwrap())
        .unwrap()
        .to_rgb8();
    let v = &out["view_mm"];
    let (x0, y1, ppm) = (
        v[0].as_f64().unwrap(),
        v[3].as_f64().unwrap(),
        out["px_per_mm"].as_f64().unwrap(),
    );
    let black_near = |cx: f64, cy: f64, r: f64| {
        img.enumerate_pixels()
            .filter(|(x, y, p)| {
                let mx = x0 + f64::from(*x) / ppm;
                let my = y1 - f64::from(*y) / ppm;
                p.0 == [0, 0, 0] && (mx - cx).abs() < r && (my - cy).abs() < r
            })
            .count()
    };
    // El SVG tiene Y hacia abajo: la L ocupa y de 10 a 40 en el documento.
    assert_eq!(black_near(15.0, 25.0, 3.0), 0, "número fuera de la L");
    assert!(black_near(5.0, 25.0, 15.0) > 0, "sin número en la L");

    // Sin label_objects no hay lista.
    let plain = c
        .ok("tlaku_render_view", json!({"doc_id": d, "grid": false}))
        .await;
    assert!(plain.get("labels").is_none(), "{plain}");
}

#[tokio::test]
async fn named_svg_elements_get_no_unnamed_note() {
    let mut c = Client::start(&[]).await;
    let d = c.open_empty().await;
    let svg = UNNAMED_SVG
        .replacen("<path ", "<path id=\"uno\" ", 1)
        .replacen("<path style", "<path id=\"dos\" style", 1);
    let rep = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": d, "ops": [{"op": "import_svg", "id": "raw", "svg": svg,
                "one_object_per_element": true}]}),
        )
        .await;
    assert!(!notes(&rep, 0).contains("no name"), "{}", notes(&rep, 0));
}
