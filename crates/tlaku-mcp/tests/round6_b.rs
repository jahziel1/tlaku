//! Ronda 6 (B): un borde compartido en todo el contorno no es un «duplicado». `duplicate` (error,
//! con `delete`) solo sale si un único objeto cubre casi entero al otro y viceversa (una copia).

mod common;

use common::Client;
use serde_json::{Value, json};

fn issues<'a>(report: &'a Value, code: &str) -> Vec<&'a Value> {
    report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == code)
        .collect()
}

async fn check(ops: Value) -> Value {
    let mut c = Client::start(&[]).await;
    let r = c
        .ok("tlaku_open_document", json!({"bed_mm": [200, 200]}))
        .await;
    let doc = r["doc_id"].as_str().unwrap().to_string();
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    c.ok("tlaku_check_design", json!({"doc_id": doc, "expand": true}))
        .await
}

fn rect(id: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({"op": "add_shape", "id": id, "shape": "rect", "w_mm": w, "h_mm": h, "at": [x, y]})
}

fn ids(list: &[&Value]) -> Vec<String> {
    list.iter()
        .flat_map(|i| i["objects"].as_array().unwrap().iter())
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn interior_piece_surrounded_by_neighbours_is_shared_edge_not_duplicate() {
    // Rejilla 3 x 3 de cuadrados de 10 mm. La del centro va al final: los 4 vecinos de los lados
    // ya existen y se reparten todo su contorno, así que pierde el 100 % de su línea, pero
    // ninguno la cubre solo.
    let mut ops = Vec::new();
    for r in 0..3 {
        for col in 0..3 {
            if (r, col) != (1, 1) {
                ops.push(rect(
                    &format!("p{r}{col}"),
                    10.0 + col as f64 * 10.0,
                    10.0 + r as f64 * 10.0,
                    10.0,
                    10.0,
                ));
            }
        }
    }
    ops.push(rect("centro", 20.0, 20.0, 10.0, 10.0));
    let rep = check(Value::Array(ops)).await;
    assert!(issues(&rep, "duplicate").is_empty(), "{rep}");
    assert!(
        ids(&issues(&rep, "shared_edge")).contains(&"centro".to_string()),
        "{rep}"
    );
    assert_eq!(rep["errors"], 0, "{rep}");
    // El aviso no manda borrar nada.
    let own: Vec<&Value> = issues(&rep, "shared_edge")
        .into_iter()
        .filter(|i| i["objects"] == json!(["centro"]))
        .collect();
    assert!(own[0]["fix_op"].is_null(), "{rep}");
}

#[tokio::test]
async fn piece_split_among_neighbours_covering_its_whole_outline_is_shared_edge() {
    // Cuatro tiras que se tocan forman un marco; la pieza del hueco pierde todo su contorno.
    let ops = json!([
        rect("sur", 0.0, 0.0, 30.0, 10.0),
        rect("norte", 0.0, 20.0, 30.0, 10.0),
        rect("oeste", 0.0, 10.0, 10.0, 10.0),
        rect("este", 20.0, 10.0, 10.0, 10.0),
        rect("hueco", 10.0, 10.0, 10.0, 10.0)
    ]);
    let rep = check(ops).await;
    assert!(issues(&rep, "duplicate").is_empty(), "{rep}");
    assert!(
        ids(&issues(&rep, "shared_edge")).contains(&"hueco".to_string()),
        "{rep}"
    );
}

#[tokio::test]
async fn exact_copies_stay_duplicates() {
    let ops = json!([
        rect("a", 10.0, 10.0, 30.0, 10.0),
        rect("b", 10.0, 10.0, 30.0, 10.0),
        rect("c", 10.0, 10.0, 30.0, 10.0)
    ]);
    let rep = check(ops).await;
    let dup = issues(&rep, "duplicate");
    assert_eq!(ids(&dup), ["b", "c"], "{rep}");
    assert!(dup.iter().all(|i| i["severity"] == "error"));
    assert_eq!(dup[0]["fix_op"]["op"], "delete");
    assert!(issues(&rep, "shared_edge").is_empty(), "{rep}");
}

#[tokio::test]
async fn piece_inlaid_in_a_hole_is_shared_edge() {
    // Un marco de 40 x 40 con un hueco de 10 x 10 y, dentro del hueco, una pieza de 10 x 10.
    let ops = json!([
        {"op": "add_shape", "id": "marco", "shape": "path",
         "d": "M0 0H40V40H0Z M15 15H25V25H15Z", "at": [10, 10]},
        rect("inlay", 25.0, 25.0, 10.0, 10.0)
    ]);
    let rep = check(ops).await;
    assert!(issues(&rep, "duplicate").is_empty(), "{rep}");
    let shared = issues(&rep, "shared_edge");
    assert!(ids(&shared).contains(&"inlay".to_string()), "{rep}");
}
