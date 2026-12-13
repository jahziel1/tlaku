//! Ronda 5 (B): la cama y las hojas se guardan en el documento, y `tlaku_import_design` dice de
//! dónde sale el tamaño de un SVG sin unidades.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn outside_bed(rep: &Value) -> usize {
    rep["issues"]
        .as_array()
        .map(|a| a.iter().filter(|i| i["code"] == "outside_bed").count())
        .unwrap_or(0)
}

/// Tres piezas de 80 x 80 en hojas de 90 x 90 (cama de 100 x 100), ya acomodadas y guardadas.
async fn saved_three_sheets(c: &mut Client, file: &str) {
    let doc = c
        .ok("tlaku_open_document", json!({"bed_mm": [100, 100]}))
        .await["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 80, "h_mm": 80, "at": [0, 0]},
            {"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 80, "h_mm": 80, "at": [0, 0]},
            {"op": "add_shape", "id": "c", "shape": "rect", "w_mm": 80, "h_mm": 80, "at": [0, 0]}
        ]}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_arrange",
            json!({"doc_id": doc, "sheet_mm": [90, 90], "max_sheets": 5, "allow_rotation": "none", "time_limit_s": 2}),
        )
        .await;
    assert_eq!(r["sheets_used"], 3, "{r}");
    c.ok("tlaku_save_as", json!({"doc_id": doc, "path": file}))
        .await;
}

#[tokio::test]
async fn bed_and_sheets_survive_save_and_reopen() {
    let dir = TempDir::new("r5-bed");
    let mut c = Client::start(&[dir.path()]).await;
    saved_three_sheets(&mut c, "hojas.tlaku").await;

    // El archivo lleva el campo `layout`.
    let text = std::fs::read_to_string(dir.join("hojas.tlaku")).unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["layout"]["bed_mm"], json!([100.0, 100.0]), "{file}");
    assert_eq!(file["layout"]["sheets"]["size_mm"], json!([90.0, 90.0]));
    assert_eq!(file["layout"]["sheets"]["count"], 3);
    assert_eq!(file["version"], 2, "el formato no cambia de versión");

    // Sin `bed_mm`: la cama sale del archivo, y las hojas vuelven solas.
    let open = c
        .ok("tlaku_open_document", json!({"path": "hojas.tlaku"}))
        .await;
    assert_eq!(open["bed_mm"], json!([100.0, 100.0]), "{open}");
    let doc = open["doc_id"].as_str().unwrap().to_string();
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert_eq!(outside_bed(&rep), 0, "{rep}");
    assert_eq!(rep["ok"], true, "{rep}");

    // Reabrir y volver a guardar conserva el campo (aunque no se rehaga el acomodo).
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "otra.tlaku"}),
    )
    .await;
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("otra.tlaku")).unwrap()).unwrap();
    assert_eq!(file["layout"]["sheets"]["count"], 3, "{file}");

    // Una pieza fuera de SU hoja se sigue marcando.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "transform", "ids": ["c"], "move_mm": [15, 0]}]}),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert_eq!(outside_bed(&rep), 1, "{rep}");
}

#[tokio::test]
async fn bed_argument_wins_over_the_file() {
    let dir = TempDir::new("r5-bed-arg");
    let mut c = Client::start(&[dir.path()]).await;
    saved_three_sheets(&mut c, "hojas.tlaku").await;

    let open = c
        .ok(
            "tlaku_open_document",
            json!({"path": "hojas.tlaku", "bed_mm": [250, 150]}),
        )
        .await;
    assert_eq!(open["bed_mm"], json!([250.0, 150.0]), "{open}");
    let doc = open["doc_id"].as_str().unwrap().to_string();
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["bed_mm"], json!([250.0, 150.0]));

    // Al guardar de nuevo queda la cama elegida por el argumento.
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "nueva.tlaku"}),
    )
    .await;
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("nueva.tlaku")).unwrap()).unwrap();
    assert_eq!(file["layout"]["bed_mm"], json!([250.0, 150.0]), "{file}");
}

#[tokio::test]
async fn an_old_file_without_layout_opens_with_the_default_bed() {
    let dir = TempDir::new("r5-bed-old");
    let mut c = Client::start(&[dir.path()]).await;
    saved_three_sheets(&mut c, "hojas.tlaku").await;
    let mut file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("hojas.tlaku")).unwrap()).unwrap();
    file.as_object_mut().unwrap().remove("layout").unwrap();
    std::fs::write(dir.join("vieja.tlaku"), file.to_string()).unwrap();

    let open = c
        .ok("tlaku_open_document", json!({"path": "vieja.tlaku"}))
        .await;
    assert_eq!(open["object_count"], 3, "{open}");
    let fresh = c.ok("tlaku_open_document", json!({})).await;
    assert_eq!(open["bed_mm"], fresh["bed_mm"], "cama de fábrica");
    assert!(
        !open["bed_mm"].to_string().contains("100.0,100.0"),
        "{open}"
    );

    // Sin hojas guardadas, `check_design` usa la cama como siempre.
    let doc = open["doc_id"].as_str().unwrap().to_string();
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(rep.get("ok").is_some(), "{rep}");
}

// ------------------------------------------------------------------ importar SVG

fn svg(head: &str) -> String {
    format!(
        r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" {head}><rect x="0" y="0" width="10" height="5" fill="none" stroke="#ff0000"/></svg>"##
    )
}

async fn import_text(c: &mut Client, doc: &str, path: &str) -> String {
    c.call("tlaku_import_design", json!({"doc_id": doc, "path": path}))
        .await
        .text()
}

#[tokio::test]
async fn import_says_where_the_size_comes_from_only_without_physical_units() {
    let dir = TempDir::new("r5-svg-units");
    let cases = [
        ("unitless.svg", r#"width="975.5" height="400""#, true),
        ("px.svg", r#"width="200px" height="100px""#, true),
        ("viewbox.svg", r#"viewBox="0 0 100 50""#, true),
        (
            "mm.svg",
            r#"width="40mm" height="20mm" viewBox="0 0 40 20""#,
            false,
        ),
        ("cm.svg", r#"width="4cm" height="2cm""#, false),
        ("in.svg", r#"width="2in" height="1in""#, false),
        ("pt.svg", r#"width="72pt" height="36pt""#, false),
    ];
    for (name, head, _) in &cases {
        std::fs::write(dir.join(name), svg(head)).unwrap();
    }
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    for (name, _, expects_note) in &cases {
        let text = import_text(&mut c, &doc, name).await;
        assert_eq!(
            text.contains("96 px per inch"),
            *expects_note,
            "{name}: {text}"
        );
        if *expects_note {
            assert!(text.contains("width_mm/height_mm"), "{name}: {text}");
        }
    }
}
