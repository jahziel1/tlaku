//! S3, etapa C: `tlaku.doc.outline`, `tlaku.ops.importSvg` (desde memoria) y `tlaku.doc.bed_mm`.

mod common;

use common::*;
use serde_json::{Map, Value, json};
use tlaku_doc::{Document, ObjectKind};
use tlaku_script::{
    ErrorKind, Limits, QuickJsEngine, ScriptEngine, run_script, run_script_full, run_script_with,
};

/// Evalúa `expr` dentro de `run` y devuelve su valor como JSON (con `doc` y los valores `values`).
fn js_with(expr: &str, doc: &Document, values: &Map<String, Value>) -> Value {
    let src = script(&format!(
        "throw new Error('OUT ' + JSON.stringify({expr}));"
    ));
    let e =
        run_script_with(&QuickJsEngine, &src, doc, &[], values, &Limits::default()).unwrap_err();
    let json = e
        .message
        .strip_prefix("OUT ")
        .unwrap_or_else(|| panic!("{expr}: {e}"));
    serde_json::from_str(json).unwrap_or(Value::Null)
}

/// Como `js_with`, con la cama del perfil activo (`bed_mm`).
fn js_bed(expr: &str, bed_mm: Option<[f64; 2]>) -> Value {
    let src = script(&format!(
        "throw new Error('OUT ' + JSON.stringify({expr}));"
    ));
    let e = run_script_full(
        &QuickJsEngine,
        &src,
        &Document::default(),
        &[],
        &Map::new(),
        bed_mm,
        &Limits::default(),
    )
    .unwrap_err();
    let json = e
        .message
        .strip_prefix("OUT ")
        .unwrap_or_else(|| panic!("{expr}: {e}"));
    serde_json::from_str(json).unwrap_or(Value::Null)
}

fn js_on(expr: &str, doc: &Document) -> Value {
    js_with(expr, doc, &Map::new())
}

/// Lo mismo que `js_on`, pero devuelve el error de la corrida (para los casos que deben fallar).
fn err_on(body: &str, doc: &Document) -> tlaku_script::ScriptError {
    run_on(&script(body), doc, &[], &Limits::default()).unwrap_err()
}

// --- tlaku.doc.outline ----------------------------------------------------------------------

#[test]
fn a_rectangle_gives_its_four_corners() {
    let doc = base_doc();
    let out = js_on(
        "(() => { const o = tlaku.doc.outline('base'); return { n: o.length, closed: o[0].closed, pts: o[0] }; })()",
        &doc,
    );
    assert_eq!(out["n"], 1);
    assert_eq!(out["closed"], true);
    let mut pts: Vec<(f64, f64)> = out["pts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
        .collect();
    assert_eq!(pts.len(), 4, "{pts:?}");
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // `base` es un rectángulo de 10 x 5 mm con la esquina inferior izquierda en el origen.
    assert_eq!(pts, vec![(0.0, 0.0), (0.0, 5.0), (10.0, 0.0), (10.0, 5.0)]);
}

#[test]
fn a_circle_respects_the_tolerance() {
    // `aro`: círculo de 8 mm de diámetro con centro en (30, 10).
    let doc = base_doc();
    let count = |tol: f64| -> usize {
        js_on(&format!("tlaku.doc.outline('aro', {tol})[0].length"), &doc)
            .as_u64()
            .unwrap() as usize
    };
    assert!(count(0.01) > count(0.1), "menos tolerancia, más puntos");
    assert!(count(0.1) > count(1.0));
    for tol in [0.01_f64, 0.1, 0.5] {
        let pts = js_on(&format!("tlaku.doc.outline('aro', {tol})[0]"), &doc);
        let pts: Vec<(f64, f64)> = pts
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
            .collect();
        let r = 4.0;
        for w in 0..pts.len() {
            let (a, b) = (pts[w], pts[(w + 1) % pts.len()]);
            // Los vértices están sobre el círculo (a 0,001 mm por el redondeo)...
            let ra = (a.0 - 30.0).hypot(a.1 - 10.0);
            assert!((ra - r).abs() < 0.01, "vértice fuera del círculo: {ra}");
            // ...y la cuerda se aparta del arco a lo sumo la tolerancia (con un 10 % de holgura).
            let mid = ((a.0 + b.0) / 2.0 - 30.0).hypot((a.1 + b.1) / 2.0 - 10.0);
            assert!(
                r - mid <= tol * 1.1 + 0.002,
                "tol {tol}: la cuerda se aparta {}",
                r - mid
            );
        }
    }
}

#[test]
fn the_default_tolerance_is_a_tenth_of_a_millimetre() {
    let doc = base_doc();
    assert_eq!(
        js_on("tlaku.doc.outline('aro')[0].length", &doc),
        js_on("tlaku.doc.outline('aro', 0.1)[0].length", &doc)
    );
    // Por debajo del mínimo (0,01) se sube al mínimo: 0,0001 da lo mismo que 0,01.
    assert_eq!(
        js_on("tlaku.doc.outline('aro', 0.0001)[0].length", &doc),
        js_on("tlaku.doc.outline('aro', 0.01)[0].length", &doc)
    );
}

#[test]
fn an_unknown_id_is_null_and_a_group_gives_all_its_contours() {
    let doc = run(
        "tlaku.ops.importSvg({ id: 'gr', svg: '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20mm\" height=\"10mm\"><rect x=\"0\" y=\"0\" width=\"5mm\" height=\"5mm\" fill=\"#ff0000\"/><rect x=\"10mm\" y=\"0\" width=\"5mm\" height=\"5mm\" fill=\"#0000ff\"/></svg>' });",
    )
    .unwrap()
    .document;
    assert_eq!(js_on("tlaku.doc.outline('no-existe')", &doc), Value::Null);
    // Dos colores = dos objetos `gr_1` y `gr_2` en el grupo `gr`.
    assert_eq!(js_on("tlaku.doc.outline('gr').length", &doc), 2);
    assert_eq!(js_on("tlaku.doc.outline('gr_1').length", &doc), 1);
}

#[test]
fn outline_needs_a_text_id_and_a_positive_tolerance() {
    let doc = base_doc();
    for body in [
        "tlaku.doc.outline(5);",
        "tlaku.doc.outline('base', 0);",
        "tlaku.doc.outline('base', -1);",
        "tlaku.doc.outline('base', 'x');",
        "tlaku.doc.outline('base', NaN);",
    ] {
        let e = err_on(body, &doc);
        assert!(matches!(e.kind, ErrorKind::Runtime), "{body}: {e:?}");
        assert_eq!(
            e.line,
            Some(2),
            "{body}: la línea del error es la de la llamada"
        );
    }
}

#[test]
fn outline_is_pure_and_does_not_change_the_document() {
    let doc = base_doc();
    let r = run_on(
        &script("tlaku.doc.outline('base'); tlaku.doc.outline('aro', 0.05);"),
        &doc,
        &[],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(r.summary.ops, 0);
    assert_eq!(json_of(&r.document), json_of(&doc));
}

#[test]
fn outline_of_an_object_with_a_transform_is_in_document_coordinates() {
    let doc = run(
        "tlaku.ops.addShape({ id: 'r', shape: 'rect', at: [0, 0], w_mm: 10, h_mm: 5 });\n\
         tlaku.ops.transform({ ids: 'r', rotate_deg: 90, pivot_mm: [0, 0], move_mm: [100, 0] });",
    )
    .unwrap()
    .document;
    let pts = js_on("tlaku.doc.outline('r')[0]", &doc);
    let xs: Vec<f64> = pts
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p[0].as_f64().unwrap())
        .collect();
    // Girado 90° alrededor del origen: x va de -5 a 0, más 100 de desplazamiento.
    let (min, max) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(
        (min - 95.0).abs() < 1e-6 && (max - 100.0).abs() < 1e-6,
        "{xs:?}"
    );
}

/// Un diseño con un solo objeto de `n` vértices (una poligonal abierta en zigzag). Se arma por JSON
/// porque un script no puede pesar más de 64 KiB.
fn zigzag(id: &str, n: usize) -> Document {
    let mut doc = base_doc();
    let mut path = vec![json!({"type": "move_to", "to": [0.0, 0.0]})];
    for i in 1..n {
        path.push(json!({"type": "line_to", "to": [(i % 1000) as f64, (i % 7) as f64]}));
    }
    let mut v = serde_json::to_value(&doc.objects[0]).unwrap();
    v["id"] = json!(id);
    v["kind"]["paths"] = json!([path]);
    doc.objects[0] = serde_json::from_value(v).unwrap();
    doc
}

#[test]
fn the_per_call_cap_cuts_with_a_message() {
    let doc = zigzag("z", 100_500);
    let e = err_on("tlaku.doc.outline('z');", &doc);
    assert!(
        e.message.contains("100000") && e.message.contains("tol_mm"),
        "{e:?}"
    );
    assert_eq!(e.line, Some(2));
}

#[test]
fn the_per_run_cap_cuts_with_a_message() {
    // 40 000 puntos por llamada: la quinta pasa de 200 000 en total.
    let doc = zigzag("z", 40_000);
    let ok = js_on(
        "(() => { let n = 0; for (let i = 0; i < 5; i++) n += tlaku.doc.outline('z')[0].length; return n; })()",
        &doc,
    );
    assert_eq!(ok, 200_000);
    let e = err_on("for (let i = 0; i < 6; i++) tlaku.doc.outline('z');", &doc);
    assert!(e.message.contains("200000"), "{e:?}");
}

#[test]
fn inspecting_does_not_have_a_design() {
    let src = "tlaku.script({ name: 'x', description: String(tlaku.doc.outline('a')), run() {} });";
    let meta = QuickJsEngine.inspect(src, &Limits::default()).unwrap();
    assert_eq!(meta.description, "null");
}

// --- tlaku.doc.bed_mm -----------------------------------------------------------------------

#[test]
fn bed_mm_is_null_without_a_profile_and_the_size_with_one() {
    assert_eq!(js_bed("tlaku.doc.bed_mm", None), Value::Null);
    assert_eq!(
        js_bed("tlaku.doc.bed_mm", Some([400.0, 415.0])),
        json!([400, 415])
    );
    // Solo dos números: nada más de la máquina.
    assert_eq!(
        js_bed(
            "Object.keys(tlaku.doc).includes('bed_mm')",
            Some([1.0, 1.0])
        ),
        true
    );
    // `run_script_with` (sin cama) da `null`.
    assert_eq!(js_on("tlaku.doc.bed_mm", &Document::default()), Value::Null);
}

#[test]
fn a_bad_bed_is_ignored() {
    for bad in [
        [f64::NAN, 3.0],
        [3.0, f64::NAN],
        [0.0, 3.0],
        [3.0, 0.0],
        [-1.0, 3.0],
        [3.0, -1.0],
        [f64::INFINITY, 3.0],
        [3.0, f64::NEG_INFINITY],
        [1e9, 5.0],
        [5.0, 1e9],
    ] {
        assert_eq!(
            js_bed("tlaku.doc.bed_mm", Some(bad)),
            Value::Null,
            "{bad:?}"
        );
    }
}

#[test]
fn a_value_named_like_the_old_reserved_key_is_just_an_undeclared_key() {
    // Antes la cama viajaba dentro de `values` bajo `$tlaku_bed_mm`; ahora esa clave no significa nada.
    let mut values = Map::new();
    values.insert("$tlaku_bed_mm".into(), json!([300, 200]));
    values.insert("n".into(), json!(3));
    assert_eq!(
        js_with("tlaku.doc.bed_mm", &Document::default(), &values),
        Value::Null
    );
    // Y como cualquier clave no declarada, no llega a `run(p)`.
    let src = params_script("n: { type: 'number', label: 'n', default: 1, min: 0, max: 9 }");
    let e = run_script_with(
        &QuickJsEngine,
        &src,
        &Document::default(),
        &[],
        &values,
        &Limits::default(),
    )
    .unwrap_err();
    let got: Value = serde_json::from_str(e.message.strip_prefix("VALUES ").unwrap()).unwrap();
    assert_eq!(got, json!({"n": 3}));
    // Con la cama de verdad, la clave tampoco la cambia.
    let src = script("throw new Error('OUT ' + JSON.stringify(tlaku.doc.bed_mm));");
    let e = run_script_full(
        &QuickJsEngine,
        &src,
        &Document::default(),
        &[],
        &values,
        Some([10.0, 20.0]),
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.message, "OUT [10,20]");
}

#[test]
fn centring_on_the_bed_moves_the_shape_to_the_middle() {
    let src = script(
        "const [w, h] = tlaku.doc.bed_mm;\n\
         tlaku.ops.addShape({ id: 'c', shape: 'rect', at: [(w - 40) / 2, (h - 20) / 2], w_mm: 40, h_mm: 20 });",
    );
    let r = run_script_full(
        &QuickJsEngine,
        &src,
        &Document::default(),
        &[],
        &Map::new(),
        Some([300.0, 200.0]),
        &Limits::default(),
    )
    .unwrap();
    let b = r.document.object("c").unwrap().bounds().unwrap();
    assert!((b.min.x - 130.0).abs() < 1e-6 && (b.min.y - 90.0).abs() < 1e-6);
}

// --- tlaku.ops.importSvg --------------------------------------------------------------------

const SMALL_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20mm\" height=\"10mm\"><rect x=\"0\" y=\"0\" width=\"20mm\" height=\"10mm\" fill=\"#ff0000\"/></svg>";

fn svg_script(extra: &str, svg: &str) -> String {
    script(&format!(
        "const id = tlaku.ops.importSvg({{ svg: {}, {extra} }});\n\
         throw new Error('ID ' + id);",
        serde_json::to_string(svg).unwrap()
    ))
}

#[test]
fn importing_a_small_svg_from_memory_works_and_returns_an_id_to_chain() {
    let src = script(&format!(
        "const id = tlaku.ops.importSvg({{ svg: {}, at: [50, 30], layer: 'Corte' }});\n\
         tlaku.ops.transform({{ ids: id, rotate_deg: 90 }});\n\
         tlaku.ops.polarArray({{ ids: id, count: 4, center_mm: [60, 35] }});",
        serde_json::to_string(SMALL_SVG).unwrap()
    ));
    let r = run_on(&src, &Document::default(), &[], &Limits::default())
        .unwrap_or_else(|e| panic!("{e:?}"));
    // El original más tres copias.
    assert_eq!(
        r.document.objects.len(),
        4,
        "{:?}",
        r.document.objects.iter().map(|o| &o.id).collect::<Vec<_>>()
    );
    assert!(
        r.document
            .objects
            .iter()
            .all(|o| matches!(o.kind, ObjectKind::Vector(_)))
    );
    assert_eq!(r.summary.ops, 3);
    // La capa pedida se creó con ese nombre.
    assert!(r.document.layers.iter().any(|l| l.name == "Corte"));
}

#[test]
fn import_svg_places_the_block_at_the_given_corner() {
    let src = script(&format!(
        "tlaku.ops.importSvg({{ id: 'logo', svg: {}, at: [50, 30] }});",
        serde_json::to_string(SMALL_SVG).unwrap()
    ));
    let r = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap();
    let b = r.document.object("logo").unwrap().bounds().unwrap();
    assert!(
        (b.min.x - 50.0).abs() < 0.01 && (b.min.y - 30.0).abs() < 0.01,
        "{b:?}"
    );
    assert!(
        (b.max.x - 70.0).abs() < 0.01 && (b.max.y - 40.0).abs() < 0.01,
        "{b:?}"
    );
}

#[test]
fn import_svg_with_a_path_is_an_error_on_the_call_line() {
    let src = script("const x = 1;\ntlaku.ops.importSvg({ path: '/etc/hosts' });");
    let e = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap_err();
    assert!(matches!(e.kind, ErrorKind::BadOp), "{e:?}");
    assert!(e.message.contains("path"), "{e:?}");
    // `script()` abre `run` en la línea 1 del archivo y el cuerpo empieza en la 2: la llamada está en la 3.
    assert_eq!(e.line, Some(3), "{e:?}");
    // También si lleva `svg` además de `path`, o si `path` es una cadena vacía.
    for body in [
        format!(
            "tlaku.ops.importSvg({{ svg: {}, path: '/etc/hosts' }});",
            serde_json::to_string(SMALL_SVG).unwrap()
        ),
        format!(
            "tlaku.ops.importSvg({{ svg: {}, path: '' }});",
            serde_json::to_string(SMALL_SVG).unwrap()
        ),
    ] {
        let e = err_on(&body, &Document::default());
        assert!(matches!(e.kind, ErrorKind::BadOp), "{body}: {e:?}");
    }
    // Sin `svg` tampoco.
    let e = err_on("tlaku.ops.importSvg({});", &Document::default());
    assert!(
        matches!(e.kind, ErrorKind::BadOp) && e.message.contains("svg"),
        "{e:?}"
    );
}

#[test]
fn import_svg_does_not_write_any_temporary_file() {
    let dir = std::env::temp_dir().join(format!("tlaku-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    run_on(
        &svg_script("", SMALL_SVG).replace("throw new Error('ID ' + id);", ""),
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap();
    assert!(!dir.exists(), "no debe crearse {}", dir.display());
}

#[test]
fn import_svg_does_not_read_linked_files() {
    // Un archivo que existe de verdad: si el importador lo leyera, saldría un objeto imagen.
    let base = std::env::temp_dir().join(format!("tlaku-s3c-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    // Un PNG de 1 x 1.
    let png = base64_png();
    let file = base.join("secreto.png");
    std::fs::write(&file, &png).unwrap();
    let abs = file.to_string_lossy().replace('\\', "/");
    for href in [
        format!("file:///{}", abs.trim_start_matches('/')),
        abs.clone(),
        "secreto.png".to_string(),
        "../secreto.png".to_string(),
    ] {
        for attr in ["href", "xlink:href"] {
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"30mm\" height=\"10mm\">\
                 <rect width=\"5mm\" height=\"5mm\" fill=\"#00ff00\"/>\
                 <image {attr}=\"{href}\" x=\"10mm\" y=\"0\" width=\"5mm\" height=\"5mm\"/></svg>"
            );
            let src = script(&format!(
                "tlaku.ops.importSvg({{ id: 'i', svg: {} }});",
                serde_json::to_string(&svg).unwrap()
            ));
            // El cwd del proceso de pruebas no importa: también se prueba el relativo desde `base`.
            let r = run_on(&src, &Document::default(), &[], &Limits::default())
                .unwrap_or_else(|e| panic!("{href}: {e:?}"));
            assert!(
                r.document
                    .objects
                    .iter()
                    .all(|o| matches!(o.kind, ObjectKind::Vector(_))),
                "{attr}={href}: no debía entrar ninguna imagen"
            );
        }
    }
    // Un SVG que SOLO trae esa imagen enlazada no tiene nada que importar.
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10mm\" height=\"10mm\"><image href=\"file://{abs}\" width=\"5mm\" height=\"5mm\"/></svg>"
    );
    let e = err_on(
        &format!(
            "tlaku.ops.importSvg({{ svg: {} }});",
            serde_json::to_string(&svg).unwrap()
        ),
        &Document::default(),
    );
    assert!(matches!(e.kind, ErrorKind::Batch), "{e:?}");
    // Y no se escribió nada junto al archivo.
    let names: Vec<_> = std::fs::read_dir(&base)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// Un PNG válido de 1 x 1 píxel.
fn base64_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]
}

#[test]
fn an_svg_with_only_embedded_images_is_an_error_not_a_file() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10mm\" height=\"10mm\"><image href=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==\" width=\"5mm\" height=\"5mm\"/></svg>";
    let e = err_on(
        &format!(
            "tlaku.ops.importSvg({{ svg: {} }});",
            serde_json::to_string(svg).unwrap()
        ),
        &Document::default(),
    );
    assert!(matches!(e.kind, ErrorKind::Batch), "{e:?}");
    assert!(e.message.to_lowercase().contains("image"), "{e:?}");
    assert_eq!(e.line, Some(2), "{e:?}");
}

#[test]
fn a_huge_svg_text_is_rejected_with_the_cap() {
    // Más de 4 MiB de texto: lo corta el tope de la operación (el mismo del MCP).
    let big = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><!--{}--></svg>",
        "a".repeat(4 * 1024 * 1024)
    );
    let e = err_on(
        &format!(
            "tlaku.ops.importSvg({{ svg: {} }});",
            serde_json::to_string(&big).unwrap()
        ),
        &Document::default(),
    );
    assert!(
        matches!(e.kind, ErrorKind::TooBig { .. } | ErrorKind::BadOp),
        "{e:?}"
    );
}

#[test]
fn an_invalid_svg_is_an_error_on_the_call_line() {
    let e = err_on(
        "tlaku.ops.importSvg({ svg: 'esto no es un SVG' });",
        &Document::default(),
    );
    assert!(matches!(e.kind, ErrorKind::Batch), "{e:?}");
    assert_eq!(e.line, Some(2), "{e:?}");
}

#[test]
fn import_svg_in_a_script_matches_the_mcp_op_by_hand() {
    // Lo mismo por el camino del MCP (`apply_ops` con la misma operación) da el mismo documento.
    use tlaku_mcp::design_ops::{AllowedDirs, Batch, parse_ops};
    let ops =
        parse_ops(&[json!({ "op": "import_svg", "id": "s", "svg": SMALL_SVG, "at": [5, 5] })])
            .unwrap();
    let allowed = AllowedDirs::default();
    let mut batch = Batch::new(Document::default(), &allowed);
    batch.run_steps(&ops, |_| Ok(())).unwrap();
    let src = script(&format!(
        "tlaku.ops.importSvg({{ id: 's', svg: {}, at: [5, 5] }});",
        serde_json::to_string(SMALL_SVG).unwrap()
    ));
    let r = run_script(
        &QuickJsEngine,
        &src,
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(json_of(&r.document), json_of(&batch.doc));
}

#[test]
fn rename_is_available_to_scripts_and_the_new_id_chains() {
    let src = script(
        "const a = tlaku.ops.addShape({ shape: 'rect', w_mm: 10, h_mm: 10, at: [0, 0] });\n\
         tlaku.ops.rename({ map: { [a]: 'sonora' } });\n\
         tlaku.ops.transform({ ids: 'sonora', move_mm: [5, 0] });",
    );
    let r = run_on(&src, &Document::default(), &[], &Limits::default())
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(r.document.objects.len(), 1);
    assert_eq!(r.document.objects[0].id, "sonora");
}

#[test]
fn group_and_ungroup_are_available_to_scripts() {
    let src = script(
        "const a = tlaku.ops.addShape({ shape: 'rect', w_mm: 10, h_mm: 10, at: [0, 0] });\n\
         const b = tlaku.ops.addShape({ shape: 'rect', w_mm: 10, h_mm: 10, at: [20, 0] });\n\
         tlaku.ops.group({ ids: [a, b], name: 'par' });\n\
         tlaku.ops.transform({ ids: 'par', move_mm: [5, 0] });\n\
         tlaku.ops.ungroup({ ids: [b] });",
    );
    let r = run_on(&src, &Document::default(), &[], &Limits::default())
        .unwrap_or_else(|e| panic!("{e:?}"));
    let o = &r.document.objects;
    assert_eq!(o.len(), 2);
    assert_eq!(o[0].group.as_deref(), Some("par"));
    assert_eq!(o[1].group, None);
    assert!(
        (o[1].transform[4] - 5.0).abs() < 1e-9,
        "{:?}",
        o[1].transform
    );
}
