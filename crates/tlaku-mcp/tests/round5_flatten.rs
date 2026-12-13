//! Ronda 5 (C): `flatten` con un SVG de mapa. El relleno de origen (por clase CSS o atributo) se
//! conserva al importar, se muestra a la IA, y un contorno sin relleno no tapa a los demás.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

/// Dos «estados» que se solapan, un «vecino» de otro color que tapa media zona y, encima de todo,
/// un contorno `fill:none` que cubre el conjunto (lo que borró todos los estados en la prueba
/// real). Los estilos van en clases CSS, como en los SVG de CorelDRAW.
const MAP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
<style>
 .fil1 {fill:#EFEEEE} .fil3 {fill:#DEDEDD} .fil2 {fill:none}
 .str1 {stroke:#C2C1C1; stroke-width:0.1}
</style>
<g id="mapa">
 <path id="Estado_A" class="fil1 str1" d="M0 0H40V40H0Z"/>
 <path id="Estado_B" class="fil1 str1" d="M30 0H70V40H30Z"/>
 <path id="Vecino" class="fil3 str1" d="M60 0H100V40H60Z"/>
 <path id="Frontera" class="fil2 str1" d="M0 0H100V40H0Z"/>
</g></svg>"##;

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

fn near(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= 0.5, "{what}: {a} != {b}");
}

#[tokio::test]
async fn svg_fills_are_reported_and_outlines_do_not_cover() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "import_svg", "id": "m", "svg": MAP_SVG, "one_object_per_element": true}
            ]}),
        )
        .await;
    let n = notes(&r, 0);
    // El relleno de origen aparece agrupado por color, con `none` para el contorno.
    assert!(n.contains("Source fill in the SVG"), "{n}");
    assert!(n.contains("#efeeee: m_1, m_2"), "{n}");
    assert!(n.contains("#dededd: m_3"), "{n}");
    assert!(n.contains("none: m_4"), "{n}");

    // Antes del arreglo esto borraba todos los estados: el contorno encima tapaba todo.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "flatten", "ids": ["m_1", "m_2", "m_3", "m_4"]}]}),
        )
        .await;
    assert_eq!(r["deleted"], json!([]), "{r}");
    let n = notes(&r, 0);
    assert!(n.contains("fill none") && n.contains("m_4"), "{n}");
    // A pierde lo que B pinta encima; B pierde lo del vecino; el vecino y el contorno quedan.
    near(area(&mut c, &doc, "m_1").await, 30.0 * 40.0, "A");
    near(area(&mut c, &doc, "m_2").await, 30.0 * 40.0, "B");
    near(area(&mut c, &doc, "m_3").await, 40.0 * 40.0, "vecino");
    near(
        area(&mut c, &doc, "m_4").await,
        100.0 * 40.0,
        "contorno intacto",
    );
}

#[tokio::test]
async fn unknown_fill_keeps_the_old_behaviour() {
    // Objetos que no vienen de un SVG no traen relleno de origen: el de arriba sí tapa.
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "add_shape", "id": "p", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [0, 0]},
                {"op": "add_shape", "id": "q", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [10, 0]},
                {"op": "flatten", "ids": ["p", "q"]}
            ]}),
        )
        .await;
    assert!(!notes(&r, 2).contains("fill none"), "{r}");
    near(area(&mut c, &doc, "p").await, 200.0, "p recortado");
}

#[tokio::test]
async fn flatten_warns_when_it_empties_most_objects() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [5, 5]},
                {"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [6, 6]},
                {"op": "add_shape", "id": "c", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [7, 7]},
                {"op": "add_shape", "id": "top", "shape": "rect", "w_mm": 50, "h_mm": 50, "at": [0, 0]},
                {"op": "flatten", "ids": ["a", "b", "c", "top"]}
            ]}),
        )
        .await;
    let n = notes(&r, 4);
    assert!(n.contains("WARNING") && n.contains("3 of 4"), "{n}");
    assert!(n.contains("tlaku_undo"), "{n}");
}

#[tokio::test]
async fn import_design_shows_source_fill_and_it_survives_save() {
    let dir = TempDir::new("r5-fill");
    std::fs::write(dir.join("mapa.svg"), MAP_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "mapa.svg", "one_object_per_element": true,
                   "id_prefix": "mx"}),
        )
        .await;
    let fills = &r["source_fill"];
    assert_eq!(fills["none"], "mx_4", "{r}");
    assert_eq!(fills["#efeeee"], "mx_1, mx_2", "{r}");

    // El relleno viaja en el documento: se guarda, se reabre y flatten sigue respetándolo.
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "mapa.tlaku"}),
    )
    .await;
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("mapa.tlaku")).unwrap()).unwrap();
    assert_eq!(file["source_fills"]["mx_4"], "none", "{file}");
    assert_eq!(file["version"], 2);
    let open = c
        .ok("tlaku_open_document", json!({"path": "mapa.tlaku"}))
        .await;
    let doc2 = open["doc_id"].as_str().unwrap().to_string();
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc2, "ops": [{"op": "flatten", "ids": ["mx_*"]}]}),
        )
        .await;
    assert_eq!(r["deleted"], json!([]), "{r}");
    near(area(&mut c, &doc2, "mx_4").await, 100.0 * 40.0, "contorno");
}
