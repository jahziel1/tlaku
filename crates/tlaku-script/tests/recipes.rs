//! La galería de recetas del manual (S3, etapa C): cada una vive en un archivo de `docs/manual/recetas/` (la
//! única copia del código), corre con sus valores por omisión sobre un diseño de prueba y su lote se aplica sin
//! error. Además el manual (es y en) debe traer **tal cual** el código de cada archivo: así lo que se lee es lo
//! que se probó.

mod common;

use common::*;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use tlaku_doc::{DesignObject, Document, ObjectKind};
use tlaku_script::{Limits, QuickJsEngine, ScriptEngine, ScriptError, ScriptRun, run_script_full};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/manual/recetas")
}

fn recipe(id: &str) -> String {
    std::fs::read_to_string(dir().join(format!("{id}.tlakuscript")))
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

const IDS: [&str; 8] = [
    "caja-con-encastres",
    "llaveros-con-nombres",
    "marco-sobre-el-contorno",
    "centrar-en-la-cama",
    "etiquetas-numeradas",
    "svg-en-matriz-polar",
    "esquinas-de-registro",
    "puntos-sobre-el-contorno",
];

fn go(
    id: &str,
    doc: &Document,
    selection: &[&str],
    values: Value,
    bed: Option<[f64; 2]>,
) -> Result<ScriptRun, ScriptError> {
    let map: Map<String, Value> = values.as_object().cloned().unwrap_or_default();
    let sel: Vec<String> = selection.iter().map(|s| s.to_string()).collect();
    run_script_full(
        &QuickJsEngine,
        &recipe(id),
        doc,
        &sel,
        &map,
        bed,
        &Limits::default(),
    )
}

fn ok(id: &str, doc: &Document, selection: &[&str]) -> ScriptRun {
    go(id, doc, selection, json!({}), Some([300.0, 200.0]))
        .unwrap_or_else(|e| panic!("{id}: {e:?}"))
}

fn bounds(o: &DesignObject) -> [f64; 4] {
    let b = o.bounds().unwrap();
    [b.min.x, b.min.y, b.max.x, b.max.y]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn the_gallery_has_exactly_these_recipes() {
    let mut found: Vec<String> = std::fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    let mut expected: Vec<String> = IDS.iter().map(|i| format!("{i}.tlakuscript")).collect();
    expected.sort();
    assert_eq!(found, expected);
}

#[test]
fn every_recipe_declares_names_and_labels_in_both_languages() {
    for id in IDS {
        let meta = QuickJsEngine
            .inspect(&recipe(id), &Limits::default())
            .unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert!(
            meta.name_en.is_some() && meta.description_en.is_some(),
            "{id}"
        );
        assert_ne!(meta.name_en.as_deref(), Some(meta.name.as_str()), "{id}");
        for p in &meta.params {
            let en = p
                .label_en
                .as_deref()
                .unwrap_or_else(|| panic!("{id}: `{}` sin label_en", p.key));
            assert_ne!(en, p.label, "{id}: `{}`", p.key);
        }
    }
}

#[test]
fn the_manuals_show_every_recipe_verbatim() {
    let manuals = [
        ("es", include_str!("../../../docs/manual/06d-scripts.md")),
        ("en", include_str!("../../../docs/manual/en/06d-scripts.md")),
    ];
    for id in IDS {
        let code = recipe(id);
        for (lang, text) in manuals {
            assert!(
                text.contains(code.trim_end()),
                "el manual ({lang}) no trae tal cual la receta `{id}`: copia el archivo completo"
            );
        }
    }
}

#[test]
fn the_box_makes_five_panels_with_the_asked_size() {
    let r = ok("caja-con-encastres", &Document::default(), &[]);
    let by = |id: &str| bounds(r.document.object(id).unwrap_or_else(|| panic!("{id}")));
    let size = |b: [f64; 4]| (b[2] - b[0], b[3] - b[1]);
    assert_eq!(r.document.objects.len(), 5);
    assert_eq!(size(by("base")), (80.0, 60.0));
    assert_eq!(size(by("frente")), (80.0, 40.0));
    assert_eq!(size(by("izquierda")), (60.0, 40.0));
    // Los dedos son recortes: cada pieza tiene más vértices que un rectángulo.
    for o in &r.document.objects {
        let ObjectKind::Vector(v) = &o.kind else {
            panic!()
        };
        assert!(v.paths[0].0.len() > 8, "{}", o.id);
    }
    // Las piezas no se pisan: van en fila con la separación pedida.
    let (b, f) = (by("base"), by("frente"));
    assert!(near(f[0] - b[2], 4.0), "{b:?} {f:?}");
}

/// ¿El punto está dentro del contorno de `o`? (par-impar sobre su primera polilínea, en mm del documento).
fn inside(o: &DesignObject, x: f64, y: f64) -> bool {
    let pts = &o.polylines()[0].points;
    let mut c = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > y) != (b.y > y) && x < (b.x - a.x) * (y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
        j = i;
    }
    c
}

#[test]
fn the_box_fingers_of_mating_edges_are_complementary() {
    let r = ok("caja-con-encastres", &Document::default(), &[]);
    let get = |id: &str| r.document.object(id).unwrap();
    // Borde de 80 mm entre la base y el frente: 9 celdas. A media profundidad del recorte (1,5 mm), lo que en
    // una pieza es macizo en la otra es hueco.
    let solid_along_x = |id: &str| -> Vec<bool> {
        let o = get(id);
        let b = bounds(o);
        (0..9)
            .map(|i| inside(o, b[0] + (i as f64 + 0.5) * 80.0 / 9.0, b[1] + 1.5))
            .collect()
    };
    let (base, front) = (solid_along_x("base"), solid_along_x("frente"));
    assert_eq!(
        base,
        [true, false, true, false, true, false, true, false, true]
    );
    for i in 0..9 {
        assert_ne!(base[i], front[i], "celda {i}");
    }
    // Borde vertical del frente (40 mm: 5 celdas) contra el de la pared izquierda: también complementarios.
    let solid_along_y = |id: &str| -> Vec<bool> {
        let o = get(id);
        let b = bounds(o);
        (0..5)
            .map(|i| inside(o, b[2] - 1.5, b[1] + (i as f64 + 0.5) * 40.0 / 5.0))
            .collect()
    };
    let (f, l) = (solid_along_y("frente"), solid_along_y("izquierda"));
    for i in 0..5 {
        assert_ne!(f[i], l[i], "celda {i}: {f:?} {l:?}");
    }
    // El de abajo del frente y el de arriba de la base cuentan cada uno 9 celdas: la esquina es de la base.
    assert!(base[0] && base[8] && !front[0] && !front[8]);
}

#[test]
fn the_key_tags_are_three_pieces_per_name_in_a_grid() {
    let r = ok("llaveros-con-nombres", &Document::default(), &[]);
    // 5 nombres: placa, agujero y texto cada uno.
    assert_eq!(r.summary.ops, 15);
    assert_eq!(r.document.objects.len(), 15);
    let plates: Vec<_> = r
        .document
        .objects
        .iter()
        .filter(|o| matches!(&o.kind, ObjectKind::Vector(v) if bounds(o)[2] - bounds(o)[0] > 6.0 && v.paths.len() == 1))
        .collect();
    assert_eq!(plates.len(), 5);
    // Todas del mismo tamaño.
    let w0 = bounds(plates[0])[2] - bounds(plates[0])[0];
    assert!(plates.iter().all(|p| near(bounds(p)[2] - bounds(p)[0], w0)));
    // Sin lista no hay nada que hacer: error claro.
    let e = go(
        "llaveros-con-nombres",
        &Document::default(),
        &[],
        json!({"names": []}),
        None,
    );
    let msg = e.unwrap_err().message;
    assert!(msg.contains("al menos un nombre"), "{msg}");
}

#[test]
fn the_frame_follows_the_outline_at_the_asked_distance() {
    let doc = base_doc();
    let r = ok("marco-sobre-el-contorno", &doc, &["base"]);
    // Se crea un solo objeto neto (el marco): las copias y los desfases se consumen.
    assert_eq!(r.summary.created, 1, "{:?}", r.summary);
    assert_eq!(r.summary.deleted, 0);
    let frame = r
        .document
        .objects
        .iter()
        .find(|o| doc.object(&o.id).is_none())
        .unwrap();
    // `base` mide 0..10 x 0..5: gap 2 + ancho 3 por cada lado.
    let b = bounds(frame);
    assert!(
        near(b[0], -5.0) && near(b[1], -5.0) && near(b[2], 15.0) && near(b[3], 10.0),
        "{b:?}"
    );
    // Con otro objeto, el marco sigue su forma: el del círculo mide su diámetro más 2 x 5.
    let c = ok("marco-sobre-el-contorno", &doc, &["aro"]);
    let f = c
        .document
        .objects
        .iter()
        .find(|o| doc.object(&o.id).is_none())
        .unwrap();
    let fb = bounds(f);
    assert!(
        near(fb[2] - fb[0], 18.0) && near(fb[3] - fb[1], 18.0),
        "{fb:?}"
    );
    // Sin selección, el error lo dice con claridad.
    let e = go("marco-sobre-el-contorno", &doc, &[], json!({}), None).unwrap_err();
    assert!(e.message.contains("Selecciona"), "{e:?}");
}

#[test]
fn centring_uses_the_bed_of_the_active_profile() {
    let doc = base_doc();
    let r = ok("centrar-en-la-cama", &doc, &["base"]);
    let b = bounds(r.document.object("base").unwrap());
    // Cama de 300 x 200: el centro de `base` (10 x 5) cae en (150, 100).
    assert!(
        near((b[0] + b[2]) / 2.0, 150.0) && near((b[1] + b[3]) / 2.0, 100.0),
        "{b:?}"
    );
    // Sin selección mueve todo el diseño junto: el círculo no se separa del rectángulo.
    let all = ok("centrar-en-la-cama", &doc, &[]);
    let (a, c) = (
        bounds(all.document.object("base").unwrap()),
        bounds(all.document.object("aro").unwrap()),
    );
    // Antes: `base` empieza en x = 0 y `aro` (8 mm de diámetro, centro en x = 30) en x = 26.
    assert!(near(c[0] - a[0], 26.0), "{a:?} {c:?}");
    // A la esquina.
    let corner = go(
        "centrar-en-la-cama",
        &doc,
        &["base"],
        json!({"where": "corner"}),
        Some([300.0, 200.0]),
    )
    .unwrap();
    let cb = bounds(corner.document.object("base").unwrap());
    assert!(near(cb[0], 0.0) && near(cb[1], 0.0));
    // Sin perfil de máquina no se inventa una cama.
    let e = go("centrar-en-la-cama", &doc, &["base"], json!({}), None).unwrap_err();
    assert!(e.message.contains("perfil"), "{e:?}");
}

#[test]
fn the_label_series_pads_the_numbers() {
    let r = ok("etiquetas-numeradas", &Document::default(), &[]);
    assert_eq!(r.summary.ops, 24);
    let texts: Vec<String> = r
        .document
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 12);
    assert!(
        texts.contains(&"PIEZA-001".to_string()) && texts.contains(&"PIEZA-012".to_string()),
        "{texts:?}"
    );
    let r = go(
        "etiquetas-numeradas",
        &Document::default(),
        &[],
        json!({"prefix": "N", "start": 98, "count": 3, "digits": 2}),
        None,
    )
    .unwrap();
    let texts: Vec<String> = r
        .document
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        texts.contains(&"N98".to_string()) && texts.contains(&"N100".to_string()),
        "{texts:?}"
    );
}

#[test]
fn the_imported_svg_is_repeated_around_the_center() {
    let r = ok("svg-en-matriz-polar", &Document::default(), &[]);
    // La pieza y siete copias.
    assert_eq!(r.document.objects.len(), 8);
    assert!(
        r.document
            .objects
            .iter()
            .all(|o| matches!(o.kind, ObjectKind::Vector(_)))
    );
    // Alrededor del origen: el conjunto queda centrado (por simetría de 8 piezas).
    let b = r.document.bounds().unwrap();
    assert!(
        (b.min.x + b.max.x).abs() < 1.0 && (b.min.y + b.max.y).abs() < 1.0,
        "{b:?}"
    );
    let r = go(
        "svg-en-matriz-polar",
        &Document::default(),
        &[],
        json!({"count": 3}),
        None,
    )
    .unwrap();
    assert_eq!(r.document.objects.len(), 3);
}

#[test]
fn the_registration_crosses_sit_at_the_four_corners() {
    let doc = base_doc();
    let r = ok("esquinas-de-registro", &doc, &["base"]);
    // Dos trazos por cruz, cuatro cruces.
    assert_eq!(r.summary.created, 8);
    let created: Vec<_> = r
        .document
        .objects
        .iter()
        .filter(|o| doc.object(&o.id).is_none())
        .collect();
    let all = created
        .iter()
        .filter_map(|o| o.bounds())
        .reduce(tlaku_doc::union)
        .unwrap();
    // Caja de `base` (0..10 x 0..5) más 5 mm de distancia más media cruz (3 mm) por cada lado.
    assert!(near(all.min.x, -8.0) && near(all.max.x, 18.0), "{all:?}");
    assert!(near(all.min.y, -8.0) && near(all.max.y, 13.0), "{all:?}");
    // Sin selección usa todo el diseño (el círculo llega hasta x = 34).
    let whole = ok("esquinas-de-registro", &doc, &[]);
    assert!(whole.document.bounds().unwrap().max.x > 38.0);
}

#[test]
fn the_dots_follow_the_outline_at_equal_distance() {
    let doc = base_doc();
    // Perímetro de `base` = 30 mm, un punto cada 8: 0, 8, 16 y 24.
    let r = ok("puntos-sobre-el-contorno", &doc, &["base"]);
    assert_eq!(r.summary.created, 4);
    // Todos sobre el contorno del rectángulo.
    for o in r
        .document
        .objects
        .iter()
        .filter(|o| doc.object(&o.id).is_none())
    {
        let b = bounds(o);
        let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let on_edge = near(cx, 0.0) || near(cx, 10.0) || near(cy, 0.0) || near(cy, 5.0);
        assert!(on_edge, "({cx}, {cy}) no está en el contorno");
    }
    // Con paso 1 sobre 30 mm salen 30 puntos (el último no repite el primero).
    let e = go(
        "puntos-sobre-el-contorno",
        &doc,
        &["base"],
        json!({"step": 1, "dot": 0.5}),
        None,
    )
    .unwrap();
    assert_eq!(e.summary.created, 30);
}
