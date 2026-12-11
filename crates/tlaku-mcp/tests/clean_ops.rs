//! Ronda 2, etapa A: las ops `simplify`, `remove_small` y `bridges`, el aviso `tiny_segments` con su
//! `fix_op`, y la unión (`boolean`) de objetos que se contienen o se enciman.

mod common;

use common::Client;
use serde_json::{Value, json};

async fn open_with(c: &mut Client, ops: Value) -> String {
    let doc = c.open_empty().await;
    c.ok("tlaku_apply_ops", json!({"doc_id": doc, "ops": ops}))
        .await;
    doc
}

/// Notas de la operación `i` de la respuesta de `tlaku_apply_ops`.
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

async fn nodes(c: &mut Client, doc: &str, id: &str) -> u64 {
    let r = c
        .ok("tlaku_get_object", json!({"doc_id": doc, "id": id}))
        .await;
    r["object"]["nodes"].as_u64().unwrap()
}

/// (cerrado, puntos) de cada contorno del objeto.
async fn contours(c: &mut Client, doc: &str, id: &str) -> Vec<Vec<[f64; 2]>> {
    let r = c
        .ok(
            "tlaku_get_object",
            json!({"doc_id": doc, "id": id, "detail": "full", "tolerance_mm": 0.01, "max_points": 2000}),
        )
        .await;
    r["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            g["points"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
                .collect()
        })
        .collect()
}

fn inside(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut yes = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            yes = !yes;
        }
    }
    yes
}

/// Profundidad de cada contorno (cuántos otros lo contienen); sirve para contornos que no se cruzan.
fn depths(polys: &[Vec<[f64; 2]>]) -> Vec<usize> {
    polys
        .iter()
        .enumerate()
        .map(|(i, p)| {
            polys
                .iter()
                .enumerate()
                .filter(|(j, q)| *j != i && inside(p[0], q))
                .count()
        })
        .collect()
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b} (±{tol})");
}

// ---------------------------------------------------------------------------- simplify

/// Círculo de radio `r` con `n` lados escrito como trayecto de rectas (segmentos muy cortos).
fn fine_circle(r: f64, n: usize) -> String {
    let mut d = String::new();
    for k in 0..n {
        let a = std::f64::consts::TAU * k as f64 / n as f64;
        d.push_str(&format!(
            "{}{:.5} {:.5} ",
            if k == 0 { "M" } else { "L" },
            r * a.cos(),
            r * a.sin()
        ));
    }
    d.push('Z');
    d
}

#[tokio::test]
async fn simplify_cuts_nodes_within_the_tolerance_and_check_design_suggests_it() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "mandala", "shape": "path", "d": fine_circle(30.0, 5000), "at": [50, 50]},
            {"op": "add_shape", "id": "cuadro", "shape": "rect", "w_mm": 20, "h_mm": 10, "at": [100, 10]}
        ]),
    )
    .await;
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    let tiny = rep["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["code"] == "tiny_segments")
        .expect("aviso tiny_segments")
        .clone();
    assert_eq!(tiny["fix_op"]["op"], "simplify", "{tiny}");
    assert_eq!(tiny["fix_op"]["ids"], json!(["mandala"]));

    let before = nodes(&mut c, &doc, "mandala").await;
    assert!(before >= 5000, "{before}");
    // Aplicar tal cual la operación que sugiere el aviso.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [tiny["fix_op"].clone()]}),
        )
        .await;
    let after = nodes(&mut c, &doc, "mandala").await;
    assert!(after < before / 20, "{before} -> {after}");
    assert!(notes(&r, 0).contains("5000 ->"), "{}", notes(&r, 0));
    // No se aleja más que la tolerancia: el área casi no cambia y la caja sigue donde estaba.
    near(
        area(&mut c, &doc, "mandala").await,
        std::f64::consts::PI * 900.0,
        6.0,
        "área",
    );
    let pts = contours(&mut c, &doc, "mandala").await;
    let worst = pts[0]
        .iter()
        .map(|p| ((p[0] - 50.0).hypot(p[1] - 50.0) - 30.0).abs())
        .fold(0.0, f64::max);
    assert!(worst <= 0.07, "se alejó {worst} mm");
    // Ya no hay aviso, y lo que ya era simple no cambia.
    let rep = c.ok("tlaku_check_design", json!({"doc_id": doc})).await;
    assert!(
        rep["issues"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["code"] != "tiny_segments"),
        "{rep}"
    );
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "simplify", "ids": "cuadro"}]}),
        )
        .await;
    assert!(notes(&r, 0).contains("unchanged"), "{}", notes(&r, 0));
    assert_eq!(r["results"][0]["changed"], json!([]));
}

#[tokio::test]
async fn simplify_validates_its_arguments_and_skips_what_is_not_a_vector() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "a", "shape": "rect", "w_mm": 10, "h_mm": 10},
            {"op": "add_text", "id": "t", "text": "Hi", "size_mm": 10}
        ]),
    )
    .await;
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "simplify", "ids": "a", "tolerance_mm": 0}]}),
        )
        .await;
    assert!(e.contains("tolerance_mm"), "{e}");
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "simplify", "ids": "t"}]}),
        )
        .await;
    assert!(notes(&r, 0).contains("not a vector"), "{}", notes(&r, 0));
}

// ------------------------------------------------------------------------ remove_small

/// Rectángulo `[x, y, w, h]` como subtrayecto de trayecto SVG.
fn rect_d(x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "M{x} {y} L{} {y} L{} {} L{x} {} Z ",
        x + w,
        x + w,
        y + h,
        y + h
    )
}

#[tokio::test]
async fn remove_small_drops_tiny_holes_and_islands_and_what_is_inside_them() {
    let mut c = Client::start(&[]).await;
    // Hoja 100x100; hueco grande 40x40 (profundidad 1) con una isla de 10x10 y otra de 0,5x0,5;
    // un agujerito de 0,5x0,5 en el material; un agujerito de 0,8 con una isla de 0,3 dentro.
    let d = [
        rect_d(0.0, 0.0, 100.0, 100.0),
        rect_d(10.0, 10.0, 40.0, 40.0),
        rect_d(15.0, 15.0, 10.0, 10.0),
        rect_d(35.0, 35.0, 0.5, 0.5),
        rect_d(70.0, 70.0, 0.5, 0.5),
        rect_d(80.0, 20.0, 0.8, 0.8),
        rect_d(80.25, 20.25, 0.3, 0.3),
    ]
    .concat();
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "p", "shape": "path", "d": d}]),
    )
    .await;
    assert_eq!(contours(&mut c, &doc, "p").await.len(), 7);

    // Solo huecos: caen el agujerito suelto y el de 0,8 con su isla; las islas chicas se quedan.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "remove_small", "ids": "p", "min_area_mm2": 1.0, "what": "holes"}
            ]}),
        )
        .await;
    let n = notes(&r, 0);
    assert!(n.contains("removed 2 hole(s) and 0 island(s)"), "{n}");
    assert!(n.contains("plus 1 contour(s) inside"), "{n}");
    assert_eq!(contours(&mut c, &doc, "p").await.len(), 4);

    // Solo islas, por tamaño: se va la isla de 0,5 y queda la de 10.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [
                {"op": "remove_small", "ids": "p", "min_size_mm": 1.0, "what": "islands"}
            ]}),
        )
        .await;
    assert!(
        notes(&r, 0).contains("0 hole(s) and 1 island(s)"),
        "{}",
        notes(&r, 0)
    );
    let polys = contours(&mut c, &doc, "p").await;
    assert_eq!(polys.len(), 3);
    assert_eq!(depths(&polys).iter().max(), Some(&2));
    // 100x100 - 40x40 + 10x10
    near(
        area(&mut c, &doc, "p").await,
        10_000.0 - 1_600.0 + 100.0,
        1e-6,
        "área",
    );

    // Sin nada por debajo del límite no cambia; sin límite es un error que dice qué dar.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "remove_small", "ids": "p", "min_size_mm": 1.0}]}),
        )
        .await;
    assert!(notes(&r, 0).contains("nothing below"), "{}", notes(&r, 0));
    let e = c
        .err(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "remove_small", "ids": "p"}]}),
        )
        .await;
    assert!(
        e.contains("min_area_mm2") && e.contains("min_size_mm"),
        "{e}"
    );
    // Con el límite por encima de todo no borra el objeto entero.
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "remove_small", "ids": "p", "min_area_mm2": 1.0e6}]}),
        )
        .await;
    assert!(notes(&r, 0).contains("every contour"), "{}", notes(&r, 0));
    assert_eq!(contours(&mut c, &doc, "p").await.len(), 3);
}

// --------------------------------------------------------------------------- bridges

/// Hoja de 100x100 con uno o dos anillos recortados (el interior de cada anillo es una isla).
async fn stencil(c: &mut Client, rings: &[(f64, f64)]) -> String {
    let mut ops =
        vec![json!({"op": "add_shape", "id": "hoja", "shape": "rect", "w_mm": 100, "h_mm": 100})];
    let mut ids = Vec::new();
    for (i, (outer, inner)) in rings.iter().enumerate() {
        let (so, si, sc) = (format!("ro{i}"), format!("ri{i}"), format!("anillo{i}"));
        ops.push(
            json!({"op": "add_shape", "id": so, "shape": "circle", "d_mm": outer, "at": [50, 50]}),
        );
        ops.push(
            json!({"op": "add_shape", "id": si, "shape": "circle", "d_mm": inner, "at": [50, 50]}),
        );
        ops.push(json!({"op": "boolean", "kind": "difference", "a": so, "b": si, "result": sc}));
        ids.push(sc);
    }
    ops.push(json!({"op": "boolean", "kind": "difference", "a": "hoja", "b": ids, "result": "plantilla"}));
    open_with(c, json!(ops)).await
}

#[tokio::test]
async fn bridges_join_the_centre_of_an_o_across_the_cut() {
    let mut c = Client::start(&[]).await;
    // «O»: hueco anillo de 40 a 24 mm; la isla es el círculo de 24.
    let doc = stencil(&mut c, &[(40.0, 24.0)]).await;
    let polys = contours(&mut c, &doc, "plantilla").await;
    assert_eq!(depths(&polys).iter().max(), Some(&2));
    let base = area(&mut c, &doc, "plantilla").await;
    near(
        base,
        10_000.0 - std::f64::consts::PI * (400.0 - 144.0),
        1.0,
        "área base",
    );

    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "bridges", "ids": "plantilla", "width_mm": 2}]}),
        )
        .await;
    let n = notes(&r, 0);
    assert!(n.contains("1 loose island(s) found, 2 bridge(s)"), "{n}");
    assert!(n.contains("0 left unjoined"), "{n}");
    // Ya no hay isla suelta: ningún contorno de profundidad par >= 2.
    let polys = contours(&mut c, &doc, "plantilla").await;
    assert!(
        depths(&polys).iter().all(|d| *d < 2),
        "{:?}",
        depths(&polys)
    );
    // Dos tiras de 2 mm por los 8 mm del anillo recortado.
    near(
        area(&mut c, &doc, "plantilla").await - base,
        2.0 * 2.0 * 8.0,
        2.0,
        "material nuevo",
    );

    // Tres puentes, y en una dirección pedida (horizontales: la caja de las tiras no sube).
    let doc2 = stencil(&mut c, &[(40.0, 24.0)]).await;
    let base = area(&mut c, &doc2, "plantilla").await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc2, "ops": [
                {"op": "bridges", "ids": "plantilla", "width_mm": 2, "min_per_island": 3}
            ]}),
        )
        .await;
    assert!(notes(&r, 0).contains("3 bridge(s)"), "{}", notes(&r, 0));
    near(
        area(&mut c, &doc2, "plantilla").await - base,
        3.0 * 2.0 * 8.0,
        2.5,
        "tres tiras",
    );

    let doc3 = stencil(&mut c, &[(40.0, 24.0)]).await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc3, "ops": [
                {"op": "bridges", "ids": "plantilla", "width_mm": 2, "angle_deg": 0}
            ]}),
        )
        .await;
    assert!(notes(&r, 0).contains("0 left unjoined"), "{}", notes(&r, 0));
    // Las dos tiras son horizontales: arriba y abajo del anillo no se tapó el hueco.
    let polys = contours(&mut c, &doc3, "plantilla").await;
    assert!(depths(&polys).iter().all(|d| *d < 2));
    for p in [[50.0, 66.0], [50.0, 34.0]] {
        let held = polys.iter().filter(|q| inside(p, q)).count();
        assert_eq!(held, 2, "el hueco de {p:?} se tapó");
    }
}

#[tokio::test]
async fn bridges_handle_an_island_inside_another_island() {
    let mut c = Client::start(&[]).await;
    // Dos anillos concéntricos: 80/60 y 40/20 -> contornos a profundidad 1, 2, 3 y 4.
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "hoja", "shape": "rect", "w_mm": 100, "h_mm": 100},
            {"op": "add_shape", "id": "a1", "shape": "circle", "d_mm": 80, "at": [50, 50]},
            {"op": "add_shape", "id": "a2", "shape": "circle", "d_mm": 60, "at": [50, 50]},
            {"op": "add_shape", "id": "b1", "shape": "circle", "d_mm": 40, "at": [50, 50]},
            {"op": "add_shape", "id": "b2", "shape": "circle", "d_mm": 20, "at": [50, 50]},
            {"op": "boolean", "kind": "difference", "a": "a1", "b": "a2", "result": "r1"},
            {"op": "boolean", "kind": "difference", "a": "b1", "b": "b2", "result": "r2"},
            {"op": "boolean", "kind": "difference", "a": "hoja", "b": ["r1", "r2"], "result": "p"}
        ]),
    )
    .await;
    let polys = contours(&mut c, &doc, "p").await;
    let mut d = depths(&polys);
    d.sort();
    assert_eq!(d, [0, 1, 2, 3, 4]);
    let base = area(&mut c, &doc, "p").await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "bridges", "ids": "p", "width_mm": 2}]}),
        )
        .await;
    let n = notes(&r, 0);
    assert!(n.contains("2 loose island(s) found, 4 bridge(s)"), "{n}");
    assert!(n.contains("0 left unjoined"), "{n}");
    let polys = contours(&mut c, &doc, "p").await;
    assert!(
        depths(&polys).iter().all(|d| *d < 2),
        "{:?}",
        depths(&polys)
    );
    // Cuatro tiras de 2 mm por 10 mm de hueco cada una.
    near(
        area(&mut c, &doc, "p").await - base,
        4.0 * 2.0 * 10.0,
        4.0,
        "material nuevo",
    );
}

#[tokio::test]
async fn bridges_say_so_when_there_is_nothing_to_join_and_validate_arguments() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "a", "shape": "circle", "d_mm": 30},
            {"op": "add_shape", "id": "b", "shape": "circle", "d_mm": 20},
            {"op": "boolean", "kind": "difference", "a": "a", "b": "b", "result": "anillo"}
        ]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "bridges", "ids": "anillo", "width_mm": 1}]}),
        )
        .await;
    assert!(
        notes(&r, 0).contains("no loose islands"),
        "{}",
        notes(&r, 0)
    );
    assert_eq!(r["results"][0]["changed"], json!([]));
    for bad in [
        json!({"width_mm": 0}),
        json!({"width_mm": 1, "min_per_island": 9}),
    ] {
        let mut op = json!({"op": "bridges", "ids": "anillo"});
        op.as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        let e = c
            .err("tlaku_apply_ops", json!({"doc_id": doc, "ops": [op]}))
            .await;
        assert!(
            e.contains("width_mm") || e.contains("min_per_island"),
            "{e}"
        );
    }
}

// ----------------------------------------------------------------------------- boolean

#[tokio::test]
async fn union_welds_a_shape_that_lies_inside_another_object() {
    let mut c = Client::start(&[]).await;
    // Informe real (a): un marco macizo y una forma dentro de él. La unión es el marco, sin hueco.
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "marco", "shape": "rect", "w_mm": 40, "h_mm": 40},
            {"op": "add_shape", "id": "dentro", "shape": "circle", "d_mm": 10, "at": [20, 20]},
            {"op": "boolean", "kind": "union", "a": ["marco", "dentro"], "result": "u"}
        ]),
    )
    .await;
    assert_eq!(contours(&mut c, &doc, "u").await.len(), 1);
    near(
        area(&mut c, &doc, "u").await,
        1600.0,
        0.01,
        "área de la unión",
    );

    // Un anillo con otra forma dentro de su hueco sigue siendo anillo + forma (no se pierde nada).
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "o", "shape": "circle", "d_mm": 40, "at": [30, 30]},
            {"op": "add_shape", "id": "i", "shape": "circle", "d_mm": 30, "at": [30, 30]},
            {"op": "boolean", "kind": "difference", "a": "o", "b": "i", "result": "anillo"},
            {"op": "add_shape", "id": "centro", "shape": "circle", "d_mm": 10, "at": [30, 30]},
            {"op": "boolean", "kind": "union", "a": ["anillo", "centro"], "result": "u"}
        ]),
    )
    .await;
    let want = std::f64::consts::PI * (400.0 - 225.0 + 25.0);
    near(area(&mut c, &doc, "u").await, want, 0.5, "anillo + centro");
}

#[tokio::test]
async fn union_of_overlapping_bridge_rectangles_and_a_contour_is_one_outline() {
    let mut c = Client::start(&[]).await;
    // Informe real (b): rectángulos de puente que se enciman entre sí y con un contorno; uno cae
    // entero dentro de otro y otro entero dentro del contorno.
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "aro", "shape": "circle", "d_mm": 40, "at": [30, 30]},
            {"op": "add_shape", "id": "p1", "shape": "rect", "w_mm": 30, "h_mm": 4, "at": [15, 28]},
            {"op": "add_shape", "id": "p2", "shape": "rect", "w_mm": 4, "h_mm": 30, "at": [28, 15]},
            {"op": "add_shape", "id": "p3", "shape": "rect", "w_mm": 10, "h_mm": 2, "at": [20, 29]},
            {"op": "add_shape", "id": "p4", "shape": "rect", "w_mm": 8, "h_mm": 3, "at": [47, 28]},
            {"op": "boolean", "kind": "union", "a": ["aro", "p1", "p2", "p3", "p4"], "result": "u"}
        ]),
    )
    .await;
    // El círculo con su cruz dentro y el puente que sale por la derecha: un solo contorno exterior.
    let polys = contours(&mut c, &doc, "u").await;
    assert_eq!(polys.len(), 1, "{} contornos", polys.len());
    // Área: círculo + la parte de p4 que sobresale (x de 50 a 55 -> 5 x 3).
    let want = std::f64::consts::PI * 400.0 + 5.0 * 3.0;
    near(area(&mut c, &doc, "u").await, want, 1.0, "área de la unión");
}

#[tokio::test]
async fn an_object_keeps_its_own_holes_when_it_is_united() {
    let mut c = Client::start(&[]).await;
    let doc = open_with(
        &mut c,
        json!([
            {"op": "add_shape", "id": "o", "shape": "circle", "d_mm": 20, "at": [10, 10]},
            {"op": "add_shape", "id": "i", "shape": "circle", "d_mm": 10, "at": [10, 10]},
            {"op": "boolean", "kind": "difference", "a": "o", "b": "i", "result": "anillo"},
            {"op": "add_shape", "id": "lejos", "shape": "rect", "w_mm": 5, "h_mm": 5, "at": [30, 0]},
            {"op": "boolean", "kind": "union", "a": ["anillo", "lejos"], "result": "u"}
        ]),
    )
    .await;
    assert_eq!(contours(&mut c, &doc, "u").await.len(), 3);
    near(
        area(&mut c, &doc, "u").await,
        std::f64::consts::PI * (100.0 - 25.0) + 25.0,
        0.5,
        "anillo + cuadro",
    );
}

#[tokio::test]
async fn bridges_work_with_a_concave_island_and_with_many_islands() {
    let mut c = Client::start(&[]).await;
    // Isla en L dentro de un hueco rectangular de 60x60: hoja 100x100 con subtrayectos
    // (hoja, hueco, isla L).
    let l = "M30 30 L60 30 L60 40 L40 40 L40 60 L30 60 Z ";
    let d = [
        rect_d(0.0, 0.0, 100.0, 100.0),
        rect_d(20.0, 20.0, 60.0, 60.0),
        l.to_string(),
    ]
    .concat();
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "p", "shape": "path", "d": d}]),
    )
    .await;
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "bridges", "ids": "p", "width_mm": 3}]}),
        )
        .await;
    assert!(notes(&r, 0).contains("0 left unjoined"), "{}", notes(&r, 0));
    let polys = contours(&mut c, &doc, "p").await;
    assert!(
        depths(&polys).iter().all(|d| *d < 2),
        "{:?}",
        depths(&polys)
    );

    // Cuarenta y nueve «O» en una cuadrícula, todas en un solo objeto.
    let mut d = rect_d(0.0, 0.0, 200.0, 200.0);
    for gx in 0..7 {
        for gy in 0..7 {
            let (x, y) = (10.0 + 28.0 * f64::from(gx), 10.0 + 28.0 * f64::from(gy));
            d.push_str(&rect_d(x, y, 20.0, 20.0));
            d.push_str(&rect_d(x + 5.0, y + 5.0, 10.0, 10.0));
        }
    }
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "g", "shape": "path", "d": d}]),
    )
    .await;
    let t = std::time::Instant::now();
    let r = c
        .ok(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "ops": [{"op": "bridges", "ids": "g", "width_mm": 2}]}),
        )
        .await;
    assert!(
        notes(&r, 0).contains("49 loose island(s) found, 98 bridge(s)")
            && notes(&r, 0).contains("0 left unjoined"),
        "{}",
        notes(&r, 0)
    );
    assert!(t.elapsed().as_secs() < 10, "tardó {:?}", t.elapsed());
}

#[tokio::test]
async fn simplify_smooths_a_staircase_edge_from_a_raster_trace() {
    let mut c = Client::start(&[]).await;
    // Un lado en escalera de 0,03 mm (como un calco de píxeles): cada peldaño es una esquina de 90°.
    let mut d = String::from("M0 0 ");
    for k in 0..600 {
        let (x, y) = (f64::from(k) * 0.03, f64::from(k) * 0.03);
        d.push_str(&format!(
            "L{:.2} {:.2} L{:.2} {:.2} ",
            x + 0.03,
            y,
            x + 0.03,
            y + 0.03
        ));
    }
    d.push_str("L0 18 Z");
    let doc = open_with(
        &mut c,
        json!([{"op": "add_shape", "id": "e", "shape": "path", "d": d}]),
    )
    .await;
    let before = nodes(&mut c, &doc, "e").await;
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [{"op": "simplify", "ids": "e"}]}),
    )
    .await;
    let after = nodes(&mut c, &doc, "e").await;
    assert!(after * 20 < before, "{before} -> {after}");
}
