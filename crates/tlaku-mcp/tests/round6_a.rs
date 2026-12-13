//! Ronda 6 (A): `rename` en `apply_ops` (ids de objetos y nombres de grupos) y la segmentación que
//! se reusa en el segundo paso de `tlaku_segment_image`. Datos sintéticos, sin red.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};
use std::io::Cursor;

const MAP_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
<style> .fil1 {fill:#EFEEEE} .fil2 {fill:none} .str1 {stroke:#C2C1C1; stroke-width:0.1} </style>
<g id="mapa">
 <path id="Estado_A" class="fil1 str1" d="M0 0H40V40H0Z"/>
 <path id="Estado_B" class="fil1 str1" d="M30 0H70V40H30Z"/>
 <path id="Frontera" class="fil2 str1" d="M0 0H100V40H0Z"/>
</g></svg>"##;

async fn three_rects(c: &mut Client) -> String {
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "add_shape", "id": "raw_3", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [0, 0]},
            {"op": "add_shape", "id": "raw_4", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [20, 0]},
            {"op": "add_shape", "id": "raw_5", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [40, 0]},
        ]}),
    )
    .await;
    doc
}

async fn ids_of(c: &mut Client, doc: &str) -> Vec<String> {
    let r = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    r["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn rename_gives_objects_their_names_and_keeps_the_geometry() {
    let dir = TempDir::new("r6-rename");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = three_rects(&mut c).await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "rename", "map": {"raw_3": "sonora", "raw_4": "chihuahua"}},
                // El nombre nuevo ya sirve en la misma operación siguiente.
                {"op": "transform", "ids": ["sonora"], "move_mm": [0, 5]}
            ]}),
        )
        .await;
    let changed = r["results"][0]["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 2, "{r}");
    assert_eq!(ids_of(&mut c, &doc).await, ["sonora", "chihuahua", "raw_5"]);
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    // La geometría no se tocó (solo el movimiento pedido en `sonora`).
    let bbox = &list["objects"][0]["bbox_mm"];
    assert_eq!(bbox[1].as_f64().unwrap().round(), 5.0, "{list}");
    let bbox = &list["objects"][1]["bbox_mm"];
    assert_eq!(bbox[0].as_f64().unwrap().round(), 20.0, "{list}");
}

#[tokio::test]
async fn rename_is_all_or_nothing_and_says_what_is_wrong() {
    let dir = TempDir::new("r6-rename-err");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = three_rects(&mut c).await;
    // Un id que no existe.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"raw_3": "a", "nope": "b"}}]}),
        )
        .await;
    assert!(msg.contains("nope") && msg.contains("No object"), "{msg}");
    // El nuevo ya existe.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"raw_3": "raw_4"}}]}),
        )
        .await;
    assert!(msg.contains("raw_4") && msg.contains("already"), "{msg}");
    // Dos objetos con el mismo nombre nuevo.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"raw_3": "x", "raw_4": "x"}}]}),
        )
        .await;
    assert!(msg.contains("'x'") && msg.contains("repeated"), "{msg}");
    // Un id inválido, y un prefijo con `*`.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"raw_3": "con espacio"}}]}),
        )
        .await;
    assert!(msg.contains("Invalid id"), "{msg}");
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"raw_*": "x"}}]}),
        )
        .await;
    assert!(msg.contains("'*'"), "{msg}");
    // Un lote donde la segunda operación falla no renombra nada.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "rename", "map": {"raw_3": "sonora"}},
                {"op": "delete", "ids": ["no_existe"]}
            ]}),
        )
        .await;
    assert!(msg.contains("ops[1]"), "{msg}");
    assert_eq!(ids_of(&mut c, &doc).await, ["raw_3", "raw_4", "raw_5"]);
}

#[tokio::test]
async fn rename_can_swap_two_ids_and_undo_reverts_it() {
    let dir = TempDir::new("r6-rename-swap");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = three_rects(&mut c).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "label": "cambio", "ops": [
            {"op": "rename", "map": {"raw_3": "raw_4", "raw_4": "raw_3"}}]}),
    )
    .await;
    // `raw_3` ahora es el rectángulo que estaba en x = 20.
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert_eq!(list["objects"][0]["id"], "raw_4", "{list}");
    assert_eq!(list["objects"][1]["id"], "raw_3", "{list}");
    let u = c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert_eq!(u["undone"], "cambio");
    assert_eq!(ids_of(&mut c, &doc).await, ["raw_3", "raw_4", "raw_5"]);
}

#[tokio::test]
async fn rename_moves_the_source_fill_with_the_object() {
    let dir = TempDir::new("r6-rename-fill");
    std::fs::write(dir.join("mapa.svg"), MAP_SVG).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_import_design",
        json!({"doc_id": doc, "path": "mapa.svg", "one_object_per_element": true,
               "id_prefix": "mx"}),
    )
    .await;
    // mx_3 es el contorno `fill:none`.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"mx_3": "frontera", "mx_1": "norte"}}]}),
    )
    .await;
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "mapa.tlaku"}),
    )
    .await;
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("mapa.tlaku")).unwrap()).unwrap();
    let fills = &file["source_fills"];
    assert_eq!(fills["frontera"], "none", "{file}");
    assert_eq!(fills["norte"], "#efeeee", "{file}");
    assert!(
        fills.get("mx_3").is_none() && fills.get("mx_1").is_none(),
        "{file}"
    );
    // `flatten` sigue respetando el contorno renombrado: no borra nada.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "flatten", "ids": ["norte", "mx_2", "frontera"]}]}),
        )
        .await;
    assert_eq!(r["deleted"], json!([]), "{r}");
}

#[tokio::test]
async fn rename_a_group_follows_members_and_the_generator_record() {
    let dir = TempDir::new("r6-rename-group");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let part = c
        .ok(
            "tlaku_generate_part",
            json!({"doc_id": doc, "generator": "box", "id": "caja",
                   "params": {"width_mm": 80, "depth_mm": 60, "height_mm": 40}}),
        )
        .await;
    assert_eq!(part["group"], "caja");
    let before = ids_of(&mut c, &doc).await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"caja": "estuche"}}]}),
    )
    .await;
    // Los ids de los miembros no cambian; sí su grupo.
    assert_eq!(ids_of(&mut c, &doc).await, before);
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert!(
        list["objects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["group"] == "estuche"),
        "{list}"
    );
    // El grupo nuevo se puede usar como referencia y el viejo ya no.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "transform", "ids": ["estuche"], "move_mm": [1, 1]}]}),
    )
    .await;
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "transform", "ids": ["caja"], "move_mm": [1, 1]}]}),
        )
        .await;
    assert!(msg.contains("caja"), "{msg}");
    // El registro del generador sigue al grupo.
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "caja.tlaku"}),
    )
    .await;
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("caja.tlaku")).unwrap()).unwrap();
    assert_eq!(file["generators"][0]["group"], "estuche", "{file}");
    // Un nombre que choca con un objeto o un grupo existente se rechaza.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "rename", "map": {"estuche": before[0]}}]}),
        )
        .await;
    assert!(msg.contains("already"), "{msg}");
}

// --- tlaku_segment_image: reuso de la última segmentación --------------------------------------

fn png_of(img: image::RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// 120 x 100 px en cuatro bandas planas de 25 filas.
fn bands() -> Vec<u8> {
    let base = [
        [110u8, 170, 230],
        [125, 125, 130],
        [40, 110, 50],
        [120, 80, 50],
    ];
    png_of(image::RgbImage::from_fn(120, 100, |_, y| {
        image::Rgb(base[(y / 25) as usize])
    }))
}

fn masks() -> Value {
    json!([{"name": "sky", "clusters": [1]}, {"name": "rest", "clusters": [2, 3, 4]}])
}

#[tokio::test]
async fn masks_without_settings_reuse_the_last_segmentation_of_that_image() {
    let dir = TempDir::new("r6-seg-reuse");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    // Paso 1 con ajustes propios (4 grupos, un peso en Y).
    let first = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 4, "y_weight": 0.3}),
        )
        .await;
    assert_eq!(first["groups"].as_array().unwrap().len(), 4, "{first}");
    assert!(first.get("reused_settings").is_none(), "{first}");

    // Referencia: los mismos ajustes escritos a mano.
    c.ok(
        "tlaku_segment_image",
        json!({"path": "p.png", "clusters": 4, "y_weight": 0.3, "write_masks": masks(),
               "width_mm": 60}),
    )
    .await;
    let explicit = std::fs::read(dir.join("p.tlaku-mask-rest.png")).unwrap();
    std::fs::remove_file(dir.join("p.tlaku-mask-rest.png")).unwrap();

    // Sin ajustes: salen los mismos grupos y las mismas máscaras, y la respuesta lo dice.
    let r = c
        .call(
            "tlaku_segment_image",
            json!({"path": "p.png", "write_masks": masks(), "width_mm": 60}),
        )
        .await;
    assert!(!r.is_error(), "{}", r.text());
    let v = r.structured();
    let reused = v["reused_settings"].as_str().unwrap();
    assert!(
        reused.contains("clusters 4") && reused.contains("y_weight 0.3"),
        "{v}"
    );
    assert!(r.text().contains("reused"), "{}", r.text());
    assert_eq!(v["groups"].as_array().unwrap().len(), 4, "{v}");
    let again = std::fs::read(dir.join("p.tlaku-mask-rest.png")).unwrap();
    assert_eq!(explicit, again, "las máscaras deben ser idénticas");

    // Solo falta uno: el resto sigue viniendo de la última (aquí se pide otro `smooth_px`).
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "write_masks": masks(), "smooth_px": 0}),
        )
        .await;
    let reused = v["reused_settings"].as_str().unwrap();
    assert!(
        reused.contains("clusters 4") && !reused.contains("smooth_px"),
        "{v}"
    );
}

#[tokio::test]
async fn different_settings_segment_again_and_a_new_image_uses_the_defaults() {
    let dir = TempDir::new("r6-seg-diff");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    std::fs::write(dir.join("q.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    c.ok(
        "tlaku_segment_image",
        json!({"path": "p.png", "clusters": 4}),
    )
    .await;
    // Con ajustes distintos se segmenta de nuevo (2 grupos), sin nota de reuso de `clusters`.
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "clusters": 2,
                   "write_masks": [{"name": "top", "clusters": [1]}]}),
        )
        .await;
    assert_eq!(v["groups"].as_array().unwrap().len(), 2, "{v}");
    let reused = v["reused_settings"].as_str().unwrap_or("");
    assert!(!reused.contains("clusters"), "{v}");
    // Otra imagen sin segmentación previa: valores por omisión (6 pedidos, salen 4 colores).
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "q.png", "write_masks": [{"name": "top", "clusters": [1]}]}),
        )
        .await;
    assert!(v.get("reused_settings").is_none(), "{v}");
    assert!(v["warnings"].to_string().contains("of the 6 asked"), "{v}");
    // Sin `write_masks` los ajustes que faltan no se reusan: vale la omisión de siempre.
    let v = c.ok("tlaku_segment_image", json!({"path": "p.png"})).await;
    assert!(v.get("reused_settings").is_none(), "{v}");
}

#[tokio::test]
async fn a_changed_image_does_not_reuse_old_settings() {
    let dir = TempDir::new("r6-seg-stale");
    std::fs::write(dir.join("p.png"), bands()).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    c.ok(
        "tlaku_segment_image",
        json!({"path": "p.png", "clusters": 4}),
    )
    .await;
    // Otra imagen con el mismo nombre (otro tamaño de archivo).
    std::fs::write(
        dir.join("p.png"),
        png_of(image::RgbImage::from_fn(60, 40, |x, _| {
            image::Rgb([if x < 30 { 250 } else { 5 }, 10, 10])
        })),
    )
    .unwrap();
    let v = c
        .ok(
            "tlaku_segment_image",
            json!({"path": "p.png", "write_masks": [{"name": "m", "clusters": [1]}]}),
        )
        .await;
    assert!(v.get("reused_settings").is_none(), "{v}");
}
