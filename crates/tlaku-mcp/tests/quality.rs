//! Imagen, calidad y medidas: calcar, importar, revisar si se puede cortar, medir y el riesgo de
//! los SVG que enlazan archivos.

mod common;

use common::{Client, TempDir, circle_png};
use serde_json::{Value, json};

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

fn issue<'a>(report: &'a Value, code: &str) -> Option<&'a Value> {
    report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["code"] == code)
}

// ------------------------------------------------------------------ calcar

#[tokio::test]
async fn trace_a_circle_gives_a_closed_contour_of_the_right_size() {
    let dir = TempDir::new("trace");
    std::fs::write(dir.join("circulo.png"), circle_png(200, 80.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    // El círculo mide 160 px de un recuadro de 200 px; width_mm es el de la FORMA: 50 mm.
    let r = c
        .call(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "circulo.png", "width_mm": 50, "at": [10, 20], "id": "logo"}),
        )
        .await;
    assert!(!r.is_error(), "{}", r.text());
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);
    let out = r.structured();
    assert_eq!(out["shapes"], 1);
    assert_eq!(out["created"], json!(["logo"]));
    assert_eq!(out["revision"], 1);
    // Ya no hay aviso de «menor de lo pedido»: la forma mide lo pedido.
    assert_eq!(out["warnings"], json!([]));
    let b: Vec<f64> = out["bbox_mm"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    near(b[2] - b[0], 50.0, 0.1, "ancho");
    near(b[3] - b[1], 50.0, 0.3, "alto (pixelado)");
    // `at` es la esquina inferior izquierda de la caja de la forma.
    near(b[0], 10.0, 0.01, "x mínima");
    near(b[1], 20.0, 0.01, "y mínima");
    assert!(out["nodes"].as_u64().unwrap() >= 4);
    // Todo el recuadro (200 px) mide 50 / 0,8 = 62,5 mm.
    near(out["size_mm"][0].as_f64().unwrap(), 62.5, 0.5, "recuadro");
    near(
        out["mm_per_px"].as_f64().unwrap(),
        0.3125,
        0.003,
        "mm por px",
    );
    let png = out["preview_png_path"].as_str().unwrap();
    assert!(std::fs::metadata(png).unwrap().len() > 100);

    let obj = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": "logo"}))
        .await;
    assert_eq!(obj["object"]["closed"], true, "{obj}");

    // Una sola entrada de deshacer.
    c.ok("tlaku_undo", json!({"doc_id": doc})).await;
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["object_count"], 0);
}

#[tokio::test]
async fn trace_validates_inputs_and_paths() {
    let dir = TempDir::new("trace-in");
    let other = TempDir::new("trace-out");
    std::fs::write(dir.join("c.png"), circle_png(100, 40.0)).unwrap();
    std::fs::write(other.join("fuera.png"), circle_png(100, 40.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    // Fuera de las carpetas permitidas, con `..` y con otra extensión.
    let outside = other.join("fuera.png");
    for path in [outside.to_str().unwrap(), "../x.png"] {
        let msg = c
            .err(
                "tlaku_trace_image",
                json!({"doc_id": doc, "path": path, "width_mm": 20}),
            )
            .await;
        assert!(msg.contains("allowed") || msg.contains(".."), "{msg}");
    }
    std::fs::write(dir.join("c.svg"), "<svg/>").unwrap();
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.svg", "width_mm": 20}),
        )
        .await;
    assert!(msg.contains("extension"), "{msg}");

    // Falta el tamaño, o vienen los dos.
    let msg = c
        .err("tlaku_trace_image", json!({"doc_id": doc, "path": "c.png"}))
        .await;
    assert!(msg.contains("width_mm"), "{msg}");
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 20, "height_mm": 20}),
        )
        .await;
    assert!(msg.contains("exactly one"), "{msg}");
    // Región fuera de la imagen y umbral inválido.
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 20, "region_px": [90, 0, 50, 50]}),
        )
        .await;
    assert!(msg.contains("region_px"), "{msg}");
    c.err(
        "tlaku_trace_image",
        json!({"doc_id": doc, "path": "c.png", "width_mm": 20, "threshold": 3}),
    )
    .await;
    // Nada cambió.
    let info = c.ok("tlaku_doc_info", json!({"doc_id": doc})).await;
    assert_eq!(info["revision"], 0);

    // Una región sí se puede calcar: el cuadrante superior izquierdo del círculo.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.png", "height_mm": 10, "region_px": [10, 10, 40, 40], "preview": false}),
        )
        .await;
    assert_eq!(r["region_px"], json!([10, 10, 40, 40]));
    assert!(r.get("preview_png_path").is_none());
}

#[tokio::test]
async fn image_objects_trace_only_from_allowed_files() {
    let dir = TempDir::new("trace-obj");
    let other = TempDir::new("trace-obj-out");
    std::fs::write(dir.join("c.png"), circle_png(100, 40.0)).unwrap();
    std::fs::write(other.join("ajena.png"), circle_png(100, 40.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;

    let imp = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 30, "at": [5, 5], "id": "foto"}),
        )
        .await;
    assert_eq!(imp["id"], "foto");
    assert_eq!(imp["layer_mode"], "image");
    assert_eq!(imp["size_mm"], json!([30.0, 30.0]));
    assert_eq!(imp["bbox_mm"], json!([5.0, 5.0, 35.0, 35.0]));
    assert_eq!(imp["image_px"], json!([100, 100]));

    // Calcar el objeto imagen del documento por su id.
    let r = c
        .ok(
            "tlaku_trace_image",
            json!({"doc_id": doc, "object_id": "foto", "width_mm": 30, "at": [40, 5]}),
        )
        .await;
    assert_eq!(r["shapes"], 1);
    // Un objeto que no es imagen.
    let first = r["created"][0].as_str().unwrap();
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc, "object_id": first, "width_mm": 30}),
        )
        .await;
    assert!(msg.contains("not an image"), "{msg}");

    // Un `.tlaku` ajeno cuya imagen apunta fuera de las carpetas permitidas no se lee.
    c.ok("tlaku_save_as", json!({"doc_id": doc, "path": "p.tlaku"}))
        .await;
    // Se cambia la ruta leyendo el JSON (en Windows las barras van escapadas en el texto).
    let text = std::fs::read_to_string(dir.join("p.tlaku")).unwrap();
    let mut project: Value = serde_json::from_str(&text).unwrap();
    let source = &mut project["objects"][0]["kind"]["source_path"];
    let saved = source
        .as_str()
        .expect("el proyecto guarda la ruta de la imagen");
    assert!(saved.ends_with("c.png"), "{saved}");
    // La ruta guardada es la normal, sin el prefijo `\\?\` de Windows.
    assert!(!saved.starts_with(r"\\?\"), "{saved}");
    *source = Value::from(other.join("ajena.png").to_str().unwrap());
    std::fs::write(
        dir.join("p.tlaku"),
        serde_json::to_string_pretty(&project).unwrap(),
    )
    .unwrap();
    let reopened = c
        .ok("tlaku_open_document", json!({"path": "p.tlaku"}))
        .await;
    let doc2 = reopened["doc_id"].as_str().unwrap().to_string();
    let msg = c
        .err(
            "tlaku_trace_image",
            json!({"doc_id": doc2, "object_id": "foto", "width_mm": 30}),
        )
        .await;
    assert!(msg.contains("allowed folders"), "{msg}");
    // Exportar tampoco incrusta ese archivo ajeno en un SVG, PDF o PNG.
    let msg = c
        .err(
            "tlaku_export",
            json!({"doc_id": doc2, "path": "salida.svg"}),
        )
        .await;
    assert!(msg.contains("cannot be exported"), "{msg}");
    assert!(!dir.join("salida.svg").exists());
    // El DXF no lleva imágenes y sí sale.
    c.ok(
        "tlaku_export",
        json!({"doc_id": doc2, "path": "salida.dxf"}),
    )
    .await;
}

#[tokio::test]
async fn import_image_needs_an_allowed_file_and_a_size() {
    let dir = TempDir::new("imp");
    let other = TempDir::new("imp-out");
    std::fs::write(dir.join("c.png"), circle_png(60, 20.0)).unwrap();
    std::fs::write(other.join("x.png"), circle_png(60, 20.0)).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    let msg = c
        .err(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": other.join("x.png").to_str().unwrap(), "width_mm": 20}),
        )
        .await;
    assert!(msg.contains("allowed"), "{msg}");
    let msg = c
        .err(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "c.png"}),
        )
        .await;
    assert!(msg.contains("width_mm"), "{msg}");
    // Por altura, y una capa que no es de imagen avisa.
    let r = c
        .ok(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "c.png", "height_mm": 20, "layer": "Corte"}),
        )
        .await;
    assert!(
        r["warnings"][0].as_str().unwrap().contains("image mode"),
        "{r}"
    );
}

// ------------------------------------------------------------------ calidad

async fn open_with(c: &mut Client, ops: Value, bed: Option<[u32; 2]>) -> String {
    let r = match bed {
        Some(b) => c.ok("tlaku_open_document", json!({"bed_mm": b})).await,
        None => c.ok("tlaku_open_document", json!({})).await,
    };
    let doc = r["doc_id"].as_str().unwrap().to_string();
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    doc
}

#[tokio::test]
async fn check_design_finds_open_duplicate_island_and_outside_and_fixes_apply() {
    let dir = TempDir::new("check");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = open_with(
        &mut c,
        json!([
            // Abierto por 0,05 mm: `close` lo cierra.
            {"op": "add_shape", "id": "casi", "shape": "path", "d": "M0 0 L20 0 L20 20 L0 20 L0 0.05", "at": [10, 10]},
            // Dos rectángulos idénticos.
            {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 30, "h_mm": 10, "at": [60, 10]},
            {"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 30, "h_mm": 10, "at": [60, 10]},
            // Un anillo con isla: tres círculos concéntricos.
            {"op": "add_shape", "id": "o1", "shape": "circle", "d_mm": 40, "at": [40, 70]},
            {"op": "add_shape", "id": "o2", "shape": "circle", "d_mm": 30, "at": [40, 70]},
            {"op": "add_shape", "id": "o3", "shape": "circle", "d_mm": 10, "at": [40, 70]},
            // Se sale de la cama de 120 x 100.
            {"op": "add_shape", "id": "fuera", "shape": "rect", "w_mm": 20, "h_mm": 10, "at": [110, 50]}
        ]),
        Some([120, 100]),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert_eq!(rep["ok"], false, "{rep}");
    let open = issue(&rep, "open_contour").expect("contorno abierto");
    assert_eq!(open["severity"], "error");
    assert_eq!(open["objects"], json!(["casi"]));
    assert_eq!(open["fix_op"]["op"], "close");
    let dup = issue(&rep, "duplicate").expect("duplicado");
    assert_eq!(dup["objects"], json!(["b"]), "el posterior sobra: {dup}");
    assert_eq!(dup["fix_op"], json!({"op": "delete", "ids": ["b"]}));
    let island = issue(&rep, "island").expect("isla");
    assert_eq!(island["objects"], json!(["o3"]));
    let outside = issue(&rep, "outside_bed").expect("fuera de la cama");
    assert_eq!(outside["objects"], json!(["fuera"]));
    assert_eq!(outside["fix_op"]["move_mm"], json!([-10.0, 0.0]));
    // Los errores van primero.
    assert_eq!(rep["issues"][0]["severity"], "error");
    assert!(rep["errors"].as_u64().unwrap() >= 3);

    // Aplicar las operaciones sugeridas deja el diseño sin errores.
    let fixes: Vec<Value> = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["severity"] == "error")
        .filter_map(|i| i.get("fix_op").cloned())
        .collect();
    assert_eq!(fixes.len() as u64, rep["errors"].as_u64().unwrap());
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": fixes}))
        .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert_eq!(rep["ok"], true, "{rep}");
    assert_eq!(rep["errors"], 0);
    // La isla sigue siendo un aviso, no un error.
    assert!(issue(&rep, "island").is_some());
}

#[tokio::test]
async fn check_design_reports_features_too_small_for_the_material() {
    let dir = TempDir::new("check-small");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "placa", "shape": "rect", "w_mm": 60, "h_mm": 40, "at": [10, 10]},
            // Agujero de 3 mm: con 3 mm de grosor debe medir al menos 4,5.
            {"op": "add_shape", "id": "hueco", "shape": "circle", "d_mm": 3, "at": [40, 30]},
            // Pieza de 2 mm en un material de 3.
            {"op": "add_shape", "id": "tira", "shape": "rect", "w_mm": 2, "h_mm": 30, "at": [80, 10]}
        ]),
        None,
    )
    .await;
    // Sin grosor ni kerf no hay avisos de tamaño.
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(issue(&rep, "too_small").is_none(), "{rep}");
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "material_thickness_mm": 3, "kerf_mm": 0.2}),
        )
        .await;
    let named: Vec<String> = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "too_small")
        .flat_map(|i| i["objects"].as_array().unwrap().iter())
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(named.contains(&"hueco".to_string()), "{rep}");
    assert!(named.contains(&"tira".to_string()), "{rep}");
    assert!(!named.contains(&"placa".to_string()), "{rep}");
    // Un grosor inválido se rechaza.
    c.err(
        "tlaku_check_design",
        json!({"doc_id": doc, "material_thickness_mm": -1}),
    )
    .await;
    // Solo los ids pedidos.
    let rep = c
        .ok(
            "tlaku_check_design",
            json!({"doc_id": doc, "ids": ["placa"], "material_thickness_mm": 3}),
        )
        .await;
    assert!(issue(&rep, "too_small").is_none(), "{rep}");
    assert_eq!(rep["objects_checked"], 1);
}

#[tokio::test]
async fn check_design_of_a_clean_part_is_ok() {
    let dir = TempDir::new("check-ok");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "p", "shape": "rounded_rect", "w_mm": 50, "h_mm": 30, "r_mm": 4, "at": [20, 20]},
            {"op": "add_shape", "id": "h", "shape": "circle", "d_mm": 8, "at": [45, 35]}
        ]),
        None,
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert_eq!(rep["ok"], true, "{rep}");
    assert_eq!(rep["errors"], 0);
    assert_eq!(rep["warnings"], 0, "{rep}");
}

// ------------------------------------------------------------------ medir

#[tokio::test]
async fn measure_gives_area_perimeter_distance_and_time() {
    let dir = TempDir::new("measure");
    let mut c = Client::start(&[dir.path()]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 20, "h_mm": 10, "at": [0, 0]},
            {"op": "add_shape", "id": "b", "shape": "rect", "w_mm": 20, "h_mm": 10, "at": [26, 0]},
            {"op": "add_shape", "id": "anillo", "shape": "rect", "w_mm": 40, "h_mm": 40, "at": [0, 30]},
            {"op": "add_shape", "id": "agujero", "shape": "rect", "w_mm": 10, "h_mm": 10, "at": [15, 45]}
        ]),
        None,
    )
    .await;
    let m = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": ["a", "anillo"], "estimate_time": false}),
        )
        .await;
    let a = &m["objects"][0];
    assert_eq!(a["id"], "a");
    near(a["area_mm2"].as_f64().unwrap(), 200.0, 1e-6, "área de a");
    near(
        a["perimeter_mm"].as_f64().unwrap(),
        60.0,
        1e-6,
        "perímetro de a",
    );
    assert_eq!(a["size_mm"], json!([20.0, 10.0]));
    assert!(m.get("time").is_none());
    // El área cuenta material: la placa con su agujero (objeto aparte) resta al medirlos juntos.
    let t = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": ["anillo", "agujero"], "estimate_time": false}),
        )
        .await;
    near(
        t["total"]["area_mm2"].as_f64().unwrap(),
        1500.0,
        1e-6,
        "área total",
    );
    near(
        t["total"]["perimeter_mm"].as_f64().unwrap(),
        200.0,
        1e-6,
        "corte total",
    );

    // Distancias: entre objetos (hueco de 6 mm), entre dos puntos.
    let d = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "from": "a", "to": "b", "estimate_time": false}),
        )
        .await;
    near(
        d["distance"]["gap_mm"].as_f64().unwrap(),
        6.0,
        1e-6,
        "hueco",
    );
    near(
        d["distance"]["distance_mm"].as_f64().unwrap(),
        26.0,
        1e-6,
        "centros",
    );
    assert_eq!(d["objects"], json!([]));
    let d = c
        .ok(
            "tlaku_measure",
            json!({"doc_id": doc, "from": [0, 0], "to": [3, 4], "estimate_time": false}),
        )
        .await;
    near(
        d["distance"]["distance_mm"].as_f64().unwrap(),
        5.0,
        1e-9,
        "3-4-5",
    );
    assert!(d["distance"].get("gap_mm").is_none());
    c.err("tlaku_measure", json!({"doc_id": doc, "from": "a"}))
        .await;

    // Tiempo estimado del documento (sin tocar ninguna máquina).
    let t = c.ok("tlaku_measure", json!({"doc_id": doc})).await;
    assert!(t["time"]["seconds"].as_f64().unwrap() > 0.0, "{t}");
    assert!(t["time"]["basis"].as_str().unwrap().contains("generic"));
}

// ------------------------------------------------------------------ SVG con enlaces

#[tokio::test]
async fn svg_cannot_read_files_outside_the_allowed_folders() {
    let dir = TempDir::new("svg-links");
    let other = TempDir::new("svg-links-out");
    let secret = other.join("secreto.png");
    std::fs::write(&secret, circle_png(40, 15.0)).unwrap();
    // Una imagen enlazada por ruta absoluta y otra relativa a la carpeta permitida.
    std::fs::write(dir.join("foto.png"), circle_png(40, 15.0)).unwrap();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="60mm" height="40mm" viewBox="0 0 60 40">
<rect x="1" y="1" width="20" height="10" fill="none" stroke="#000"/>
<image x="0" y="0" width="30" height="30" href="{abs}"/>
<image x="30" y="0" width="30" height="30" xlink:href="file://{abs}"/>
<image x="30" y="10" width="20" height="20" xlink:href="foto.png"/>
</svg>"##,
        abs = secret.display()
    );
    std::fs::write(dir.join("enlaces.svg"), &svg).unwrap();
    let mut c = Client::start(&[dir.path()]).await;
    let doc = c.open_empty().await;
    // Como texto y como archivo permitido: solo entra el rectángulo.
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [
            {"op": "import_svg", "id": "texto", "svg": svg},
            {"op": "import_svg", "id": "archivo", "path": "enlaces.svg"}
        ]}),
    )
    .await;
    let opened = c
        .ok("tlaku_open_document", json!({"path": "enlaces.svg"}))
        .await;
    for d in [doc.as_str(), opened["doc_id"].as_str().unwrap()] {
        let l = c.ok("tlaku_list_objects", json!({"doc_id": d})).await;
        let kinds: Vec<&str> = l["objects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["kind"].as_str().unwrap())
            .collect();
        assert!(
            !kinds.is_empty() && kinds.iter().all(|k| *k == "vector"),
            "{l}"
        );
    }

    // Un SVG que solo enlaza archivos (sin ninguna forma) antes se importaba como imagen: copiaba
    // el archivo ajeno junto al SVG, donde el agente ya podía leerlo o calcarlo.
    let only_links = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40"><image x="0" y="0" width="30" height="30" href="{}"/></svg>"##,
        secret.display()
    );
    std::fs::write(dir.join("solo.svg"), &only_links).unwrap();
    let msg = c
        .err("tlaku_open_document", json!({"path": "solo.svg"}))
        .await;
    // (El texto del motor sale en el idioma del entorno; solo importa que falle.)
    assert!(msg.contains("solo.svg"), "{msg}");
    c.err(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "import_svg", "svg": only_links}]}),
    )
    .await;
    let copies: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("solo") && n != "solo.svg" || n.starts_with("img"))
        .collect();
    assert!(copies.is_empty(), "se copiaron archivos ajenos: {copies:?}");
}
