//! Comportamiento: rutas, atomicidad, conflictos de revisión, deshacer y el flujo completo.

mod common;

use common::{Client, TempDir};
use serde_json::{Value, json};

fn ids(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

// ---------------------------------------------------------------- rutas

#[tokio::test]
async fn paths_outside_allowed_dirs_are_rejected() {
    let allowed = TempDir::new("allowed");
    let other = TempDir::new("other");
    std::fs::write(
        other.join("secreto.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg'/>",
    )
    .unwrap();
    let mut c = Client::start(&[allowed.path()]).await;
    let doc = c.open_empty().await;

    // Leer fuera.
    let msg = c
        .err(
            "tlaku_open_document",
            json!({"path": other.join("secreto.svg").to_str().unwrap()}),
        )
        .await;
    assert!(msg.contains("outside the allowed folders"), "{msg}");
    // Escribir fuera.
    let msg = c
        .err(
            "tlaku_export",
            json!({"doc_id": doc, "path": other.join("x.svg").to_str().unwrap()}),
        )
        .await;
    assert!(msg.contains("outside the allowed folders"), "{msg}");
    assert!(!other.join("x.svg").exists());
    // `..` que escapa.
    let escape = format!(
        "{}/../{}/x.svg",
        allowed.path().display(),
        other.path().file_name().unwrap().to_string_lossy()
    );
    let msg = c
        .err("tlaku_save_as", json!({"doc_id": doc, "path": escape}))
        .await;
    assert!(msg.contains("'..'") || msg.contains("outside"), "{msg}");
    // Absoluta ajena clásica.
    let msg = c
        .err("tlaku_open_document", json!({"path": "/etc/hosts"}))
        .await;
    assert!(msg.contains("outside the allowed folders"), "{msg}");
    // import_svg desde un archivo fuera.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "import_svg", "path": other.join("secreto.svg").to_str().unwrap()}]}),
        )
        .await;
    assert!(msg.contains("outside the allowed folders"), "{msg}");
    // render_view con save_to fuera.
    let msg = c
        .err(
            "tlaku_render_view",
            json!({"doc_id": doc, "save_to": other.join("v.png").to_str().unwrap()}),
        )
        .await;
    assert!(msg.contains("outside the allowed folders"), "{msg}");
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_escaping_the_allowed_dir_is_rejected() {
    let allowed = TempDir::new("sym-allowed");
    let other = TempDir::new("sym-other");
    std::fs::write(
        other.join("fuera.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg'/>",
    )
    .unwrap();
    std::os::unix::fs::symlink(other.path(), allowed.join("atajo")).unwrap();
    let mut c = Client::start(&[allowed.path()]).await;
    let doc = c.open_empty().await;
    let msg = c
        .err("tlaku_open_document", json!({"path": "atajo/fuera.svg"}))
        .await;
    assert!(msg.contains("outside") || msg.contains("symlink"), "{msg}");
    let msg = c
        .err(
            "tlaku_export",
            json!({"doc_id": doc, "path": "atajo/nuevo.svg"}),
        )
        .await;
    assert!(msg.contains("outside") || msg.contains("symlink"), "{msg}");
    assert!(!other.join("nuevo.svg").exists());
}

#[tokio::test]
async fn without_allow_dir_no_file_is_touched() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let msg = c
        .err("tlaku_export", json!({"doc_id": doc, "path": "/tmp/x.svg"}))
        .await;
    assert!(
        msg.contains("--allow-dir") || msg.contains("allowed"),
        "{msg}"
    );
}

#[tokio::test]
async fn existing_files_need_overwrite() {
    let dir = TempDir::new("overwrite");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "add_shape", "shape": "circle", "d_mm": 10}]}),
    )
    .await;
    c.ok("tlaku_export", json!({"doc_id": doc, "path": "a.svg"}))
        .await;
    let msg = c
        .err("tlaku_export", json!({"doc_id": doc, "path": "a.svg"}))
        .await;
    assert!(msg.contains("overwrite"), "{msg}");
    c.ok(
        "tlaku_export",
        json!({"doc_id": doc, "path": "a.svg", "overwrite": true}),
    )
    .await;
}

// ---------------------------------------------------------------- lotes

#[tokio::test]
async fn batch_is_atomic() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let before = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "add_shape", "id": "uno", "shape": "rect", "w_mm": 10, "h_mm": 10},
                {"op": "add_shape", "id": "dos", "shape": "circle", "d_mm": 5},
                {"op": "transform", "ids": ["no_existe"], "move_mm": [1, 1]}
            ]}),
        )
        .await;
    assert!(msg.contains("ops[2]") && msg.contains("no_existe"), "{msg}");
    let after = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(after["revision"], before["revision"]);
    assert_eq!(after["object_count"], 0);
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert_eq!(list["total"], 0);
    // Y los ids reservados por el lote fallido quedan libres.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "add_shape", "id": "uno", "shape": "rect", "w_mm": 10, "h_mm": 10}]}),
    )
    .await;
}

#[tokio::test]
async fn invalid_parameters_name_the_op_and_field() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let cases = [
        (
            json!({"op": "add_shape", "shape": "rect", "w_mm": -5, "h_mm": 10}),
            "w_mm",
        ),
        (json!({"op": "add_shape", "shape": "circle"}), "d_mm"),
        (
            json!({"op": "add_shape", "shape": "rect", "w_mm": 5, "h_mm": 5, "radius": 1}),
            "radius",
        ),
        (json!({"op": "volar"}), "volar"),
        (
            json!({"op": "add_shape", "shape": "path", "d": "M 0 0 Q"}),
            "path",
        ),
        (json!({"op": "add_text", "text": ""}), "text"),
    ];
    for (op, needle) in cases {
        let msg = c
            .err(
                "tlaku_apply_ops",
                json!({"doc_id": doc, "ops": [op.clone()]}),
            )
            .await;
        assert!(msg.contains("ops[0]"), "{op}: {msg}");
        assert!(msg.to_lowercase().contains(needle), "{op}: {msg}");
    }
    let r = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(r["object_count"], 0);
}

#[tokio::test]
async fn base_revision_conflict_lists_what_changed() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r1 = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "base_revision": 0, "label": "primero",
                   "ops": [{"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 10, "h_mm": 10}]}),
        )
        .await;
    assert_eq!(r1["revision"], 1);
    // Otro "agente" siguió desde la revisión 0: conflicto con explicación.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "base_revision": 0,
                   "ops": [{"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 10, "h_mm": 10}]}),
        )
        .await;
    assert!(msg.contains("revision"), "{msg}");
    assert!(
        msg.contains("primero"),
        "el conflicto debe decir qué cambió: {msg}"
    );
    assert!(
        msg.contains("tlaku_doc_info") || msg.contains("current"),
        "{msg}"
    );
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["revision"], 1);
    assert_eq!(info["object_count"], 1);
    // Con la revisión buena pasa.
    let r2 = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "base_revision": 1,
                   "ops": [{"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 10, "h_mm": 10}]}),
        )
        .await;
    assert_eq!(r2["revision"], 2);
    // Lo mismo en las otras herramientas que cambian el documento.
    let msg = c
        .err(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "Corte", "power_pct": 50, "base_revision": 0}),
        )
        .await;
    assert!(msg.contains("revision"), "{msg}");
}

#[tokio::test]
async fn dry_run_changes_nothing_but_reports_the_result() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "dry_run": true,
                   "ops": [{"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 20, "h_mm": 10}]}),
        )
        .await;
    assert_eq!(r["dry_run"], true);
    assert_eq!(r["applied"], false);
    assert_eq!(ids(&r["created"]), ["a"]);
    assert_eq!(r["objects"][0]["bbox_mm"], json!([0.0, 0.0, 20.0, 10.0]));
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["revision"], 0);
    assert_eq!(info["object_count"], 0);
}

#[tokio::test]
async fn undo_reverts_the_last_batch() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "label": "uno", "ops": [{"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 10, "h_mm": 10}]}),
    )
    .await;
    let r2 = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "label": "dos", "ops": [{"op": "add_shape", "id": "b", "shape": "circle", "d_mm": 4}]}),
        )
        .await;
    assert_eq!(r2["revision"], 2);
    let u = c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert_eq!(u["undone"], "dos");
    assert_eq!(u["undo_depth"], 1);
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 1);
    // La revisión sube también al deshacer (nunca se repite un número).
    assert_eq!(u["revision"], 3);
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert_eq!(list["total"], 1);
    let u = c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    assert_eq!(u["undone"], "uno");
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
    let msg = c.err("tlaku_undo", json!({"doc_id": doc})).await;
    assert!(msg.to_lowercase().contains("nothing"), "{msg}");
}

// ---------------------------------------------------------------- operaciones

#[tokio::test]
async fn operations_edit_geometry_as_documented() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "add_shape", "id": "r", "shape": "rect", "w_mm": 40, "h_mm": 20},
                {"op": "add_shape", "id": "c", "shape": "circle", "d_mm": 10, "at": [20, 10]},
                {"op": "duplicate", "ids": "c", "new_ids": "c2", "offset_mm": [10, 0]},
                {"op": "transform", "ids": ["r"], "move_mm": [5, 5]},
                {"op": "transform", "ids": ["r"], "fit_into": [0, 0, 100, 100], "keep_aspect": true},
                {"op": "boolean", "kind": "difference", "a": "r", "b": ["c"], "result": "marco"},
                {"op": "offset", "ids": ["marco"], "distance_mm": 1, "result": "grande"},
                {"op": "set_layer", "ids": ["grande"], "layer": "Grabado"},
                {"op": "delete", "ids": ["c2"]}
            ]}),
        )
        .await;
    assert_eq!(r["revision"], 1);
    let list = c
        .ok(
            "tlaku_list_objects",
            json!({"doc_id": doc, "layer": "Grabado"}),
        )
        .await;
    let found: Vec<String> = list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(found, ["grande"]);
    let g = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "marco"}))
        .await["object"]
        .clone();
    assert_eq!(g["closed"], true);
    // fit_into con keep_aspect: el rectángulo 40x20 llena el ancho de 100.
    let b = &g["bbox_mm"];
    let width = b[2].as_f64().unwrap() - b[0].as_f64().unwrap();
    assert!((width - 100.0).abs() < 0.01, "{g}");
}

#[tokio::test]
async fn svg_text_import_and_open_document_formats() {
    let dir = TempDir::new("formats");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><rect x="0" y="0" width="40" height="20" fill="none" stroke="#000"/></svg>"##;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "import_svg", "id": "logo", "svg": svg}]}),
        )
        .await;
    assert!(!ids(&r["created"]).is_empty());
    c.ok("tlaku_export", json!({"doc_id": doc, "path": "logo.svg"}))
        .await;
    c.ok("tlaku_export", json!({"doc_id": doc, "path": "logo.dxf"}))
        .await;
    c.ok("tlaku_export", json!({"doc_id": doc, "path": "logo.pdf"}))
        .await;
    c.ok("tlaku_export", json!({"doc_id": doc, "path": "logo.png"}))
        .await;
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "logo.tlaku"}),
    )
    .await;
    for f in ["logo.svg", "logo.dxf", "logo.pdf", "logo.png", "logo.tlaku"] {
        assert!(dir.join(f).metadata().unwrap().len() > 0, "{f}");
    }
    // Reabrir cada formato que se sabe leer.
    for f in ["logo.svg", "logo.dxf", "logo.pdf", "logo.tlaku"] {
        let r = c.ok("tlaku_open_document", json!({"path": f})).await;
        assert!(r["object_count"].as_u64().unwrap() >= 1, "{f}: {r}");
    }
    // Extensión que no se lee.
    let msg = c
        .err("tlaku_open_document", json!({"path": "logo.png"}))
        .await;
    assert!(msg.contains("extension") || msg.contains(".tlaku"), "{msg}");
}

#[tokio::test]
async fn set_layer_validates_ranges() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    for (args, needle) in [
        (json!({"power_pct": 120}), "power_pct"),
        (json!({"power_pct": -1}), "power_pct"),
        (json!({"speed_mm_min": 0}), "speed"),
        (json!({"passes": 0}), "passes"),
    ] {
        let mut a = json!({"doc_id": doc, "layer": "Corte"});
        a.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        let msg = c.err("tlaku_set_layer", a).await;
        assert!(msg.contains(needle), "{needle}: {msg}");
    }
    let r = c
        .ok(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "Corte", "mode": "fill", "speed_mm_min": 600, "power_pct": 55.5, "name": "Marcado"}),
        )
        .await;
    let layer = &r["layer"];
    assert_eq!(layer["name"], "Marcado");
    assert_eq!(layer["mode"], "fill");
    assert_eq!(layer["power_pct"], 55.5);
    assert_eq!(layer["speed_mm_min"], 600.0);
}

// ---------------------------------------------------------------- flujo completo

#[tokio::test]
async fn full_flow_box_text_render_export() {
    let dir = TempDir::new("flow");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    let gens = c.ok("tlaku_list_part_generators", json!({})).await;
    assert!(
        gens["generators"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["id"] == "box")
    );

    let part = c
        .ok(
            "tlaku_generate_part",
            json!({"doc_id": doc, "generator": "box", "id": "caja",
                   "params": {"width_mm": 80, "depth_mm": 60, "height_mm": 40}, "label": "Caja 80x60x40"}),
        )
        .await;
    assert_eq!(part["group"], "caja");
    assert!(ids(&part["created"]).len() >= 4, "{part}");
    let rev = part["revision"].as_u64().unwrap();

    // Un parámetro inventado o fuera de rango se rechaza con su nombre.
    let msg = c
        .err(
            "tlaku_generate_part",
            json!({"doc_id": doc, "generator": "box", "params": {"alto": 3}}),
        )
        .await;
    assert!(
        msg.contains("alto") && msg.contains("Valid parameters"),
        "{msg}"
    );
    let msg = c
        .err(
            "tlaku_generate_part",
            json!({"doc_id": doc, "generator": "no_hay"}),
        )
        .await;
    assert!(msg.contains("Available"), "{msg}");

    let before = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    let top = before["bbox_mm"][3].as_f64().unwrap();
    let text = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "base_revision": rev, "label": "rótulo", "ops": [
                {"op": "add_text", "id": "rotulo", "text": "MI CAJA", "size_mm": 6, "at": [0.0, top + 5.0], "layer": "Grabado"}
            ]}),
        )
        .await;
    assert_eq!(text["created"], json!(["rotulo"]));

    let view = c
        .call("tlaku_render_view", json!({"doc_id": doc, "max_px": 512}))
        .await;
    assert!(!view.is_error(), "{}", view.text());
    assert_eq!(view.content_types(), ["text", "image", "resource_link"]);
    let s = view.structured();
    assert!(
        s["width_px"]
            .as_u64()
            .unwrap()
            .max(s["height_px"].as_u64().unwrap())
            <= 512
    );
    let png_path = std::path::PathBuf::from(s["png_path"].as_str().unwrap());
    let bytes = std::fs::read(&png_path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    // La imagen que viaja en el mensaje es el mismo PNG, en base64.
    assert_eq!(view.raw["content"][1]["mimeType"], "image/png");
    assert!(
        view.raw["content"][1]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBOR")
    );

    // Un máximo mayor que el permitido se rechaza.
    let msg = c
        .err("tlaku_render_view", json!({"doc_id": doc, "max_px": 5000}))
        .await;
    assert!(msg.contains("max_px"), "{msg}");

    let exp = c
        .ok("tlaku_export", json!({"doc_id": doc, "path": "caja.svg"}))
        .await;
    let path = std::path::PathBuf::from(exp["path"].as_str().unwrap());
    assert!(path.starts_with(dir.path()));
    let svg = std::fs::read_to_string(&path).unwrap();
    assert!(
        svg.contains("<svg") && svg.contains("<path"),
        "{}",
        &svg[..svg.len().min(300)]
    );
    assert!(exp["bytes"].as_u64().unwrap() > 500);

    // Guardar como proyecto y volver a abrirlo: mismo contenido.
    c.ok(
        "tlaku_save_as",
        json!({"doc_id": doc, "path": "caja.tlaku"}),
    )
    .await;
    let reopened = c
        .ok("tlaku_open_document", json!({"path": "caja.tlaku"}))
        .await;
    let orig = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(reopened["object_count"], orig["object_count"]);
    assert_eq!(reopened["bbox_mm"], orig["bbox_mm"]);
}

#[tokio::test]
async fn list_objects_paginates_and_filters() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    let mut ops = Vec::new();
    for i in 0..12 {
        ops.push(json!({"op": "add_shape", "id": format!("r{i:02}"), "shape": "rect", "w_mm": 5, "h_mm": 5, "at": [i * 10, 0],
                        "layer": if i % 2 == 0 { "Corte" } else { "Grabado" }}));
    }
    ops.push(json!({"op": "add_text", "id": "t", "text": "hola", "size_mm": 4}));
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    let p1 = c
        .ok("tlaku_list_objects", json!({"doc_id": doc, "limit": 5}))
        .await;
    assert_eq!(p1["total"], 13);
    assert_eq!(p1["objects"].as_array().unwrap().len(), 5);
    assert!(p1["next_offset"].is_number());
    let p3 = c
        .ok(
            "tlaku_list_objects",
            json!({"doc_id": doc, "limit": 5, "offset": 10}),
        )
        .await;
    assert_eq!(p3["objects"].as_array().unwrap().len(), 3);
    assert!(p3["next_offset"].is_null());
    let corte = c
        .ok(
            "tlaku_list_objects",
            json!({"doc_id": doc, "layer": "Corte", "kind": "vector"}),
        )
        .await;
    assert_eq!(corte["total"], 6);
    let texts = c
        .ok("tlaku_list_objects", json!({"doc_id": doc, "kind": "text"}))
        .await;
    assert_eq!(texts["total"], 1);
}

#[tokio::test]
async fn add_text_takes_direction_and_kerning_and_reports_them() {
    let mut c = Client::start(&[]).await;
    let doc = c.open_empty().await;
    // Con letras latinas y la fuente de un trazo del programa (siempre disponible), la dirección y
    // el kerning por par y por hueco se guardan y se devuelven al listar los objetos.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{
                "op": "add_text", "id": "t", "text": "AVA", "size_mm": 10,
                "direction": "rtl",
                "kerning": {"pairs": [{"pair": "AV", "value": -120}], "gaps": [{"index": 2, "value": 40}]}
            }]}),
        )
        .await;
    assert!(r.to_string().contains("\"t\""), "{r}");
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    let t = &list["objects"][0];
    assert_eq!(t["direction"], "rtl", "{t}");
    assert_eq!(t["kerning"]["pairs"][0]["pair"], "AV");
    assert_eq!(t["kerning"]["pairs"][0]["value"], -120.0);
    assert_eq!(t["kerning"]["gaps"][0]["index"], 2);
    // Un valor fuera de rango se rechaza con el nombre del campo y el rango.
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{
                "op": "add_text", "text": "AV", "size_mm": 10,
                "kerning": {"pairs": [{"pair": "AV", "value": 5000}]}
            }]}),
        )
        .await;
    assert!(msg.contains("ops[0]") && msg.contains("-1000"), "{msg}");
    let msg = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "add_text", "text": "AV", "size_mm": 10, "direction": "up"}]}),
        )
        .await;
    assert!(msg.contains("ops[0]") && msg.contains("rtl"), "{msg}");
    let list = c.ok("tlaku_list_objects", json!({"doc_id": doc})).await;
    assert_eq!(list["total"], 1, "los lotes rechazados no dejan nada");
}
