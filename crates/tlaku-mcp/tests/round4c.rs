//! Ronda 4, etapa C: respuestas compactas, capa de imagen al importar, aviso de texto de un trazo
//! en una capa de relleno, filtro y tamaño al importar un SVG, ids por prefijo, `offset` por
//! objeto, `morph` y el conteo de piezas y huecos.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

fn bbox(v: &Value) -> [f64; 4] {
    let a = v.as_array().unwrap();
    [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())
}

async fn apply(c: &mut Client, doc: &str, ops: Value) -> Value {
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await
}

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

async fn box_of(c: &mut Client, doc: &str, id: &str) -> [f64; 4] {
    let o = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": id}))
        .await;
    bbox(&o["object"]["bbox_mm"])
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

// ------------------------------------------------------------------ 1. respuestas compactas

#[tokio::test]
async fn long_id_lists_are_summarized_unless_full_ids() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = apply(
        &mut c,
        &doc,
        json!([
            {"op": "add_shape", "id": "sq", "shape": "rect", "w_mm": 2, "h_mm": 2},
            {"op": "duplicate", "ids": "sq", "offset_mm": [3, 0], "count": 60}
        ]),
    )
    .await;
    assert_eq!(r["created"].as_array().unwrap().len(), 20, "{r}");
    assert_eq!(r["more"]["created"], json!(41), "{r}");
    assert!(r["ranges"][0].as_str().unwrap().contains("(61 ids)"), "{r}");
    // Por operación, también resumido; y los objetos con caja, solo 20.
    assert_eq!(r["results"][1]["created"].as_array().unwrap().len(), 20);
    assert_eq!(r["results"][1]["more"]["created"], json!(40));
    assert_eq!(r["objects"].as_array().unwrap().len(), 20);

    // Borrar por prefijo: 60 ids, resumidos; el objeto base sigue.
    let r = apply(&mut c, &doc, json!([{"op": "delete", "ids": "sq_copy_*"}])).await;
    assert_eq!(r["deleted"].as_array().unwrap().len(), 20, "{r}");
    assert_eq!(r["more"]["deleted"], json!(40), "{r}");
    assert_eq!(r["object_count"], json!(1), "{r}");

    // Con full_ids sale la lista completa.
    apply(
        &mut c,
        &doc,
        json!([{"op": "duplicate", "ids": "sq", "offset_mm": [3, 0], "count": 45}]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "full_ids": true,
                   "ops": [{"op": "delete", "ids": ["sq_copy_*"]}]}),
        )
        .await;
    assert_eq!(r["deleted"].as_array().unwrap().len(), 45, "{r}");
    assert!(r.get("more").is_none() && r.get("ranges").is_none(), "{r}");
}

#[tokio::test]
async fn a_prefix_needs_text_before_the_star_and_must_match_something() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    apply(
        &mut c,
        &doc,
        json!([{"op": "add_shape", "id": "a_1", "shape": "rect", "w_mm": 2, "h_mm": 2}]),
    )
    .await;
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "delete", "ids": "*"}]}),
        )
        .await;
    assert!(e.contains("prefix"), "{e}");
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "delete", "ids": "zz_*"}]}),
        )
        .await;
    assert!(e.contains("No object or group"), "{e}");
}

#[tokio::test]
async fn union_of_a_prefix_fuses_the_contours_into_one_object() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = apply(
        &mut c,
        &doc,
        json!([
            {"op": "add_shape", "id": "t_1", "shape": "rect", "w_mm": 10, "h_mm": 10},
            {"op": "add_shape", "id": "t_2", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [5, 0]},
            {"op": "add_shape", "id": "t_3", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [10, 0]},
            {"op": "boolean", "kind": "union", "a": "t_*", "result": "fused"}
        ]),
    )
    .await;
    assert_eq!(r["object_count"], json!(1), "{r}");
    let b = box_of(&mut c, &doc, "fused").await;
    near(b[2] - b[0], 20.0, 0.01, "ancho");
    near(area(&mut c, &doc, "fused").await, 200.0, 0.5, "área");
}

// ------------------------------------------------------------------ 2. importar imagen

#[tokio::test]
async fn import_image_creates_a_new_named_layer_in_image_mode() {
    let dir = TempDir::new("r4c-img");
    std::fs::write(dir.join("c.png"), common::circle_png(64, 20.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 30, "layer": "Foto"}),
        )
        .await;
    assert_eq!(r["layer_mode"], json!("image"), "{r}");
    assert!(
        !r["warnings"].to_string().contains("not in image mode"),
        "{r}"
    );
    // Una capa que ya existe en otro modo no se cambia: solo se avisa.
    c.ok(
        "tlaku_set_layer",
        json!({"doc_id": doc, "layer": "Trazos", "mode": "line"}),
    )
    .await;
    let r = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 30, "layer": "Trazos"}),
        )
        .await;
    assert_eq!(r["layer_mode"], json!("line"), "{r}");
    assert!(
        r["warnings"].to_string().contains("not in image mode"),
        "{r}"
    );
}

// ------------------------------------------------------------------ 3. texto de un trazo

#[tokio::test]
async fn single_line_text_in_a_fill_layer_warns_when_it_is_added() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    // «Grabado» nace en modo relleno: la fuente por omisión (Hershey) no se rellenaría.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "add_text", "text": "Hola", "size_mm": 8, "layer": "Grabado"}]),
    )
    .await;
    let n = notes(&r, 0);
    assert!(
        n.contains("single-line") && n.contains("outline font"),
        "{n}"
    );
    // En una capa de línea no hay nada que avisar.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "add_text", "text": "Hola", "size_mm": 8, "layer": "Corte"}]),
    )
    .await;
    assert!(!notes(&r, 0).contains("single-line"), "{r}");
}

// ------------------------------------------------------------------ 4. SVG: filtro y tamaño

const MAP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
  width="100mm" height="50mm" viewBox="0 0 100 50">
  <path id="MX-JAL" inkscape:label="Jalisco" d="M0 0H10V10H0Z" fill="#ff0000"/>
  <path id="MX-COL" d="M20 0H30V10H20Z" fill="#ff0000"><title>Colima</title></path>
  <path id="MX-NAY" d="M40 0H50V10H40Z" fill="#ff0000"/>
  <g id="paises"><path d="M60 0H70V10H60Z" fill="#ff0000"/><path d="M80 0H90V10H80Z" fill="#ff0000"/></g>
</svg>"##;

#[tokio::test]
async fn import_design_can_keep_or_drop_elements_by_name() {
    let dir = TempDir::new("r4c-only");
    std::fs::write(dir.join("m.svg"), MAP_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "m.svg", "only": ["Col*", "MX-NAY"], "id_prefix": "e"}),
        )
        .await;
    assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["names"], json!({"e_1": "Colima", "e_2": "MX-NAY"}), "{r}");
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    // skip: quita por el nombre del grupo (los elementos no tienen nombre propio).
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "m.svg", "skip": ["paises", "MX-*"], "id_prefix": "e"}),
        )
        .await;
    assert_eq!(
        r["names"],
        json!({"e_1": "Jalisco", "e_2": "Colima"}),
        "{r}"
    );
    assert!(r["warnings"].to_string().contains("left out 3"), "{r}");
    // Sin coincidencias: error con los nombres que sí hay.
    let e = c
        .err(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "m.svg", "only": ["Nada"]}),
        )
        .await;
    assert!(e.contains("Jalisco") && e.contains("Colima"), "{e}");
}

#[tokio::test]
async fn import_svg_op_filters_and_sets_the_final_width() {
    let dir = TempDir::new("r4c-op");
    std::fs::write(dir.join("m.svg"), MAP_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "import_svg", "path": "m.svg", "id": "mx",
                "only": ["Jalisco", "Colima"], "width_mm": 60}]),
    )
    .await;
    assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r}");
    // La caja de los dos (0..30 mm de ancho en el SVG) pasa a medir 60 mm.
    let (a, b) = (
        box_of(&mut c, &doc, "mx_1").await,
        box_of(&mut c, &doc, "mx_2").await,
    );
    near(a[0].min(b[0]), 0.0, 0.01, "x mínima");
    near(a[2].max(b[2]), 60.0, 0.01, "x máxima");
    near(a[2] - a[0], 20.0, 0.01, "cada cuadrado pasa de 10 a 20 mm");
    assert!(notes(&r, 0).contains("Scaled by 2.0"), "{}", notes(&r, 0));
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "import_svg", "path": "m.svg",
                   "width_mm": 10, "height_mm": 10}]}),
        )
        .await;
    assert!(e.contains("not both"), "{e}");
}

// ------------------------------------------------------------------ 5. por objeto

fn squares(n: usize, side: f64, gap: f64) -> Vec<Value> {
    (0..n)
        .map(|i| {
            json!({"op": "add_shape", "id": format!("p_{}", i + 1), "shape": "rect",
                   "w_mm": side, "h_mm": side, "at": [i as f64 * (side + gap), 0]})
        })
        .collect()
}

#[tokio::test]
async fn offset_each_works_object_by_object_without_merging() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    // Tocándose (gap 0): offset normal los fundiría; each, no.
    apply(&mut c, &doc, json!(squares(3, 10.0, 0.0))).await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "offset", "ids": "p_*", "distance_mm": -1, "each": true,
                "keep_inputs": false}]),
    )
    .await;
    assert_eq!(r["object_count"], json!(3), "{r}");
    assert_eq!(r["changed"], json!(["p_1", "p_2", "p_3"]), "{r}");
    for (i, id) in ["p_1", "p_2", "p_3"].iter().enumerate() {
        let b = box_of(&mut c, &doc, id).await;
        near(b[0], i as f64 * 10.0 + 1.0, 0.01, "x");
        near(b[2] - b[0], 8.0, 0.01, "ancho");
    }
    // Con keep_inputs (por omisión) salen objetos nuevos, uno por entrada.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "offset", "ids": ["p_1", "p_2"], "distance_mm": 1, "each": true,
                "result": "halo"}]),
    )
    .await;
    assert_eq!(r["created"], json!(["halo_1", "halo_2"]), "{r}");
    let b = box_of(&mut c, &doc, "halo_2").await;
    near(b[2] - b[0], 10.0, 0.01, "8 + 2 mm");
}

#[tokio::test]
async fn morph_opens_and_closes_each_object_in_place() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    // `spiky`: cuadrado de 20 con una púa de 0,4 x 6 mm; `plain`: cuadrado aparte, intacto.
    apply(
        &mut c,
        &doc,
        json!([
            {"op": "add_shape", "id": "spiky", "shape": "polygon", "closed": true,
             "points": [[0,0],[20,0],[20,9.8],[26,9.8],[26,10.2],[20,10.2],[20,20],[0,20]]},
            {"op": "add_shape", "id": "plain", "shape": "rect", "w_mm": 20, "h_mm": 20, "at": [40, 0]},
        ]),
    )
    .await;
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "morph", "ids": ["spiky", "plain"], "kind": "open", "radius_mm": 0.5}]),
    )
    .await;
    assert_eq!(r["changed"], json!(["spiky", "plain"]), "{r}");
    assert_eq!(r["object_count"], json!(2), "{r}");
    let b = box_of(&mut c, &doc, "spiky").await;
    near(b[2], 20.0, 0.06, "la púa se fue");
    let b = box_of(&mut c, &doc, "plain").await;
    near(b[2] - b[0], 20.0, 0.02, "el cuadrado queda igual");

    // Cierre: una ranura de 0,4 mm se tapa; el resto no cambia de tamaño.
    apply(
        &mut c,
        &doc,
        json!([{"op": "add_shape", "id": "slit", "shape": "polygon", "closed": true,
                "at": [0, 40],
                "points": [[0,0],[20,0],[20,20],[10.2,20],[10.2,8],[9.8,8],[9.8,20],[0,20]]}]),
    )
    .await;
    let before = area(&mut c, &doc, "slit").await;
    apply(
        &mut c,
        &doc,
        json!([{"op": "morph", "ids": "slit", "kind": "close", "radius_mm": 0.5}]),
    )
    .await;
    let after = area(&mut c, &doc, "slit").await;
    assert!(after > before + 2.0, "{before} -> {after}");
    let b = box_of(&mut c, &doc, "slit").await;
    near(b[2] - b[0], 20.0, 0.02, "ancho");

    // Radio absurdo: error claro; un radio que borra el objeto lo deja y avisa.
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "morph", "ids": "plain", "kind": "open", "radius_mm": 0}]}),
        )
        .await;
    assert!(e.contains("radius_mm"), "{e}");
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "morph", "ids": "plain", "kind": "open", "radius_mm": 30}]}),
        )
        .await;
    assert!(e.contains("vanish"), "{e}");
}

// ------------------------------------------------------------------ 6. material y huecos

#[tokio::test]
async fn import_reports_loose_pieces_and_holes() {
    let dir = TempDir::new("r4c-stats");
    // Un cuadrado de 20 con un hueco de 5, una isla de 4 dentro del hueco... y una miga de 0,5.
    std::fs::write(
        dir.join("e.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
  <path fill="#000" fill-rule="evenodd" d="M0 0H20V20H0Z M5 5H15V15H5Z M8 8H12V12H8Z"/>
  <path fill="#000" d="M40 0H40.5V0.5H40Z"/>
  <path fill="#000" d="M60 0H80V20H60Z"/>
</svg>"##,
    )
    .unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "e.svg"}),
        )
        .await;
    let m = &r["material"];
    assert_eq!(m["pieces"], json!(4), "{r}");
    assert_eq!(m["tiny_pieces"], json!(1), "{r}");
    assert_eq!(m["holes"], json!(1), "{r}");
    // Con el tamaño final: la miga de 0,5 mm pasa a 1 mm y deja de contar como diminuta.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    let r = c
        .ok(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "e.svg", "width_mm": 160}),
        )
        .await;
    assert_eq!(r["material"]["tiny_pieces"], json!(0), "{r}");
    // Y la nota de la operación `import_svg` dice lo mismo.
    let r = apply(
        &mut c,
        &doc,
        json!([{"op": "import_svg", "path": "e.svg", "id": "e2"}]),
    )
    .await;
    assert!(
        notes(&r, 0).contains("Material check: 4 loose piece"),
        "{}",
        notes(&r, 0)
    );
}

#[tokio::test]
async fn a_lace_like_svg_is_flagged_by_its_piece_count() {
    let dir = TempDir::new("r4c-lace");
    // 3000 cuadritos de 0,6 mm: el conteo tiene que ser rápido y avisar.
    let mut d = String::new();
    for i in 0..3000 {
        let (x, y) = (f64::from(i % 60) * 2.0, f64::from(i / 60) * 2.0);
        d.push_str(&format!("M{x} {y}h0.6v0.6h-0.6Z "));
    }
    std::fs::write(
        dir.join("lace.svg"),
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="130mm" height="110mm" viewBox="0 0 130 110"><path fill="#000" d="{d}"/></svg>"##
        ),
    )
    .unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let t = std::time::Instant::now();
    let r = c
        .call(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "lace.svg"}),
        )
        .await;
    assert!(!r.is_error(), "{}", r.text());
    assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    let m = &r.structured()["material"];
    assert_eq!(m["pieces"], json!(3000), "{m}");
    assert_eq!(m["tiny_pieces"], json!(3000), "{m}");
    assert!(r.text().contains("lace-like"), "{}", r.text());
}
