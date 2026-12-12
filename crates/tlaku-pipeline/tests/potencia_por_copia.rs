//! Datos variables: potencia y velocidad distintas por copia («Una copia por fila»).
//!
//! La interfaz resuelve el trabajo antes de enviarlo: parte la capa en una capa derivada por cada
//! valor distinto (la primera copia se queda con la original), mueve ahí los objetos de cada copia
//! y deja las posiciones forzadas seguidas. Estas pruebas arman el documento tal como queda
//! resuelto (ver `apps/desktop/src/features/variables/layerVars.ts`) y comprueban que el motor
//! lo traduce a G-code con la potencia de cada copia en sus objetos y en el orden de las capas.

use tlaku_core::bezpath::BezPath;
use tlaku_core::{Point, Polyline, Rgb};
use tlaku_doc::affine::IDENTITY;
use tlaku_doc::{
    DesignObject, DeviceProfile, Document, JobOptions, LayerSettings, ObjectKind, VectorObject,
};
use tlaku_pipeline::{build, gcode};

const GRABADO: Rgb = Rgb(255, 0, 0);
const COPIA_2: Rgb = Rgb(255, 0, 1);
const COPIA_3: Rgb = Rgb(255, 0, 2);
const CORTE: Rgb = Rgb(0, 0, 255);

/// Cuadrado de 10 mm cuyo borde izquierdo está en `x`.
fn square(id: &str, layer: Rgb, x: f64) -> DesignObject {
    let pts = [(x, 10.0), (x + 10.0, 10.0), (x + 10.0, 20.0), (x, 20.0)];
    DesignObject {
        id: id.into(),
        layer,
        transform: IDENTITY,
        kind: ObjectKind::Vector(VectorObject::new(vec![BezPath::from(&Polyline {
            points: pts.iter().map(|&(x, y)| Point::new(x, y)).collect(),
            closed: true,
        })])),
        locked: false,
        hidden: false,
        group: None,
        priority: None,
        power_scale: None,
        shape: None,
        start: None,
        manual_tabs: Vec::new(),
        array: None,
    }
}

fn layer(color: Rgb, name: &str, power: f64, speed: f64, order: Option<u32>) -> LayerSettings {
    LayerSettings {
        name: name.into(),
        power,
        speed,
        passes: 2,
        air: true,
        order,
        ..LayerSettings::for_color(color)
    }
}

/// Lo que el G-code dice de una capa: su color, potencia (S) y las X de sus movimientos.
struct Section {
    color: String,
    s_values: Vec<u32>,
    xs: Vec<f64>,
    header: String,
}

fn sections(g: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for line in g.lines() {
        if let Some(rest) = line.strip_prefix("; Capa ") {
            out.push(Section {
                color: rest.split_whitespace().next().unwrap().to_string(),
                s_values: Vec::new(),
                xs: Vec::new(),
                header: rest.to_string(),
            });
        } else if line == "M5" {
            // Lo que sigue (volver al origen) no es de ninguna capa.
            break;
        } else if let Some(s) = out.last_mut() {
            for word in line.split_whitespace() {
                if let Some(v) = word.strip_prefix('S') {
                    s.s_values.push(v.parse().unwrap());
                } else if let Some(x) = word.strip_prefix('X') {
                    s.xs.push(x.parse().unwrap());
                }
            }
        }
    }
    out
}

fn job_gcode(doc: &Document) -> String {
    let device = DeviceProfile::default();
    let job = build(doc, &device, &JobOptions::default(), None).unwrap();
    gcode(&job, &device)
}

#[test]
fn tres_filas_con_tres_potencias_van_cada_una_en_su_capa_y_en_orden() {
    // Resuelto: la copia 1 en la capa original (20 %), la 2 en una derivada (35 %) y la 3 en otra
    // (50 %); posiciones forzadas seguidas y el corte, que estaba en la 2, corrido a la 4.
    let doc = Document {
        objects: vec![
            square("a", GRABADO, 0.0),
            square("a-1", COPIA_2, 20.0),
            square("a-2", COPIA_3, 40.0),
            square("c", CORTE, 60.0),
        ],
        layers: vec![
            layer(GRABADO, "Grabado", 20.0, 500.0, Some(1)),
            layer(COPIA_2, "Grabado (35 %)", 35.0, 500.0, Some(2)),
            layer(COPIA_3, "Grabado (50 %)", 50.0, 500.0, Some(3)),
            layer(CORTE, "Corte", 80.0, 300.0, Some(4)),
        ],
        ..Document::default()
    };
    let g = job_gcode(&doc);
    let s = sections(&g);
    assert_eq!(s.len(), 4, "{g}");
    let colores: Vec<&str> = s.iter().map(|x| x.color.as_str()).collect();
    assert_eq!(colores, ["#ff0000", "#ff0001", "#ff0002", "#0000ff"], "{g}");
    // Potencia (S, en milésimas) y ubicación de cada copia.
    for (sec, (potencia, x)) in s
        .iter()
        .zip([(200, 0.0), (350, 20.0), (500, 40.0), (800, 60.0)])
    {
        assert!(
            sec.s_values.contains(&potencia),
            "{} sin S{potencia}\n{g}",
            sec.color
        );
        assert!(
            sec.s_values.iter().all(|&v| v == potencia || v == 0),
            "{} mezcla potencias: {:?}\n{g}",
            sec.color,
            sec.s_values
        );
        assert!(
            sec.xs.iter().all(|&v| (x..=x + 10.0).contains(&v)),
            "{} fuera de su copia: {:?}\n{g}",
            sec.color,
            sec.xs
        );
    }
    // Todo lo demás de la capa original se hereda: pasadas y aire.
    assert!(s[1].header.contains("pasadas=2"), "{}", s[1].header);
    assert!(g.contains("M8"), "{g}");
}

#[test]
fn sin_orden_forzado_las_capas_derivadas_salen_juntas_en_el_orden_de_las_copias() {
    let doc = Document {
        objects: vec![
            square("a", GRABADO, 0.0),
            square("a-1", COPIA_2, 20.0),
            square("a-2", COPIA_3, 40.0),
            square("c", CORTE, 60.0),
        ],
        layers: vec![
            layer(GRABADO, "Grabado", 20.0, 500.0, None),
            layer(COPIA_2, "Grabado (35 %)", 35.0, 500.0, None),
            layer(COPIA_3, "Grabado (50 %)", 50.0, 500.0, None),
            layer(CORTE, "Corte", 80.0, 300.0, None),
        ],
        ..Document::default()
    };
    let g = job_gcode(&doc);
    let colores: Vec<String> = sections(&g).into_iter().map(|x| x.color).collect();
    assert_eq!(colores, ["#ff0000", "#ff0001", "#ff0002", "#0000ff"], "{g}");
}

#[test]
fn las_filas_con_el_mismo_valor_comparten_capa() {
    // Filas 1 y 3 con 20 % y la 2 con 35 %: dos capas; la original lleva las copias 1 y 3.
    let doc = Document {
        objects: vec![
            square("a", GRABADO, 0.0),
            square("a-1", COPIA_2, 20.0),
            square("a-2", GRABADO, 40.0),
        ],
        layers: vec![
            layer(GRABADO, "Grabado", 20.0, 500.0, None),
            layer(COPIA_2, "Grabado (35 %)", 35.0, 500.0, None),
        ],
        ..Document::default()
    };
    let g = job_gcode(&doc);
    let s = sections(&g);
    assert_eq!(s.len(), 2, "{g}");
    assert!(s[0].s_values.contains(&200) && !s[0].s_values.contains(&350));
    assert!(s[1].s_values.contains(&350) && !s[1].s_values.contains(&200));
    assert!(
        s[0].xs.iter().any(|&x| x <= 10.0) && s[0].xs.iter().any(|&x| x >= 40.0),
        "{g}"
    );
    assert!(s[1].xs.iter().all(|&x| (20.0..=30.0).contains(&x)));
}

#[test]
fn la_velocidad_por_copia_llega_al_gcode() {
    let doc = Document {
        objects: vec![square("a", GRABADO, 0.0), square("a-1", COPIA_2, 20.0)],
        layers: vec![
            layer(GRABADO, "Grabado", 20.0, 1000.0, None),
            layer(COPIA_2, "Grabado (1500 mm/min)", 20.0, 1500.0, None),
        ],
        ..Document::default()
    };
    let g = job_gcode(&doc);
    let s = sections(&g);
    assert!(s[0].header.contains("velocidad=1000"), "{}", s[0].header);
    assert!(s[1].header.contains("velocidad=1500"), "{}", s[1].header);
    assert!(g.contains("F1000") && g.contains("F1500"), "{g}");
}
