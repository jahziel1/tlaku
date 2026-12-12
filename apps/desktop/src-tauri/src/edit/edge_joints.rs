//! Comando `apply_edge_joint`: pone una unión (dedos, cola de milano o pestaña-ranura) en una
//! arista recta de un objeto del diseño y, si se pide, la contraparte en otra arista de la misma
//! longitud (de otro objeto o del mismo).
//!
//! Los objetos llegan en coordenadas de documento (con su `transform`) y vuelven igual, con el
//! mismo id y transform identidad; solo vuelven los que cambian. La geometría vive en
//! `tlaku_parts::edge_joints`; aquí solo se localizan las aristas.
//!
//! **Numeración.** Un objeto se parte en subtrayectos (`split_subpaths` sobre sus curvas, en
//! orden) y la arista `edge` de un subtrayecto es su `edge`-ésimo segmento dibujado (ver
//! `contour_edges`). La interfaz numera igual (`features/parts/edgeModel.ts`) y una prueba fija
//! los dos lados con el mismo rectángulo.
//!
//! Los parámetros o aristas inválidos no son un fallo del comando: vuelven en `error` (con el
//! campo, si aplica) para marcarlos mientras se edita, como en `generate_part`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tlaku_core::Point;
use tlaku_core::bezpath::PathSeg;
use tlaku_doc::{BezPath, DesignObject, ObjectKind, VectorObject, affine};
use tlaku_geom::split_subpaths;
use tlaku_i18n::tr;
use tlaku_parts::PartsError;
use tlaku_parts::edge_joints::{
    EdgeJointParams, EdgeRole, apply_edges, check_same_length, edge_length,
};

/// Una arista: objeto, subtrayecto dentro del objeto y arista dentro del subtrayecto.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EdgeRef {
    pub object: String,
    pub subpath: usize,
    pub edge: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct EdgeJointResult {
    /// Los objetos que cambian (mismo id, en el orden de entrada); vacío si hay error.
    pub objects: Vec<DesignObject>,
    pub error: Option<PartsError>,
    /// Avisos ya traducidos.
    pub warnings: Vec<String>,
}

fn failed(e: PartsError) -> EdgeJointResult {
    EdgeJointResult {
        objects: Vec::new(),
        error: Some(e),
        warnings: Vec::new(),
    }
}

/// Subtrayectos de un objeto vectorial, en coordenadas de documento.
fn subpaths(o: &DesignObject) -> Vec<BezPath> {
    o.curves().iter().flat_map(split_subpaths).collect()
}

/// ¿El contorno `k` está dentro de otro del mismo objeto (un hueco)? Su material queda afuera,
/// así que una unión «hacia afuera» entraría en el material: no se admite.
fn is_hole(subs: &[BezPath], k: usize) -> bool {
    let Some(&PathSeg::MoveTo { to }) = subs[k].0.first() else {
        return false;
    };
    subs.iter().enumerate().any(|(j, other)| {
        j != k
            && other
                .flatten(0.01)
                .iter()
                .any(|f| f.closed && f.points.len() >= 3 && inside(&f.points, to))
    })
}

fn inside(poly: &[Point], p: Point) -> bool {
    let mut odd = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// Núcleo puro de `apply_edge_joint` (sin Tauri), para poder probarlo. `role` es el papel de la
/// arista `a`; la `b` lleva el contrario.
pub fn run(
    objects: &[DesignObject],
    a: &EdgeRef,
    b: Option<&EdgeRef>,
    role: EdgeRole,
    params: &EdgeJointParams,
) -> EdgeJointResult {
    let refs: Vec<(&EdgeRef, EdgeRole)> = std::iter::once((a, role))
        .chain(b.map(|b| (b, role.opposite())))
        .collect();
    // Los objetos que se tocan, con sus subtrayectos.
    let mut subs: BTreeMap<usize, Vec<BezPath>> = BTreeMap::new();
    let mut holes: BTreeMap<usize, Vec<BezPath>> = BTreeMap::new();
    let mut located: Vec<(usize, &EdgeRef, EdgeRole)> = Vec::new();
    for &(r, role) in &refs {
        let Some(i) = objects.iter().position(|o| o.id == r.object) else {
            return failed(PartsError::general(tr!(
                "desktop.edit.edge_joints.missing",
                id = crate::edit::quoted(&r.object)
            )));
        };
        let o = &objects[i];
        match &o.kind {
            ObjectKind::Vector(v) if v.code.is_none() => {}
            _ => {
                return failed(PartsError::general(tr!(
                    "desktop.edit.edge_joints.not_editable",
                    id = crate::edit::quoted(&o.id)
                )));
            }
        }
        if o.locked {
            return failed(PartsError::general(tr!(
                "desktop.edit.edge_joints.locked",
                id = crate::edit::quoted(&o.id)
            )));
        }
        let list = subs.entry(i).or_insert_with(|| subpaths(o));
        if r.subpath >= list.len() {
            return failed(PartsError::general(tr!(
                "desktop.edit.edge_joints.no_contour",
                id = crate::edit::quoted(&o.id),
                index = r.subpath + 1,
                count = list.len()
            )));
        }
        if is_hole(list, r.subpath) {
            return failed(PartsError::general(tr!(
                "desktop.edit.edge_joints.hole",
                id = crate::edit::quoted(&o.id),
                index = r.subpath + 1
            )));
        }
        located.push((i, r, role));
    }

    // Las dos aristas deben medir lo mismo.
    if let [(i, ra, _), (j, rb, _)] = located[..] {
        let lengths = edge_length(&subs[&i][ra.subpath], ra.edge)
            .and_then(|la| edge_length(&subs[&j][rb.subpath], rb.edge).map(|lb| (la, lb)));
        match lengths {
            Ok((la, lb)) => {
                if let Err(e) = check_same_length(la, lb) {
                    return failed(e);
                }
            }
            Err(e) => return failed(e),
        }
    }

    // Se agrupan por contorno: dos aristas del mismo contorno se aplican juntas.
    let mut jobs: BTreeMap<(usize, usize), Vec<(usize, EdgeRole)>> = BTreeMap::new();
    for &(i, r, role) in &located {
        jobs.entry((i, r.subpath)).or_default().push((r.edge, role));
    }
    let mut warnings: Vec<String> = Vec::new();
    for (&(i, s), list) in &jobs {
        match apply_edges(&subs[&i][s], list, params) {
            Ok(out) => {
                subs.get_mut(&i).expect("objeto localizado")[s] = out.path;
                holes.entry(i).or_default().extend(out.holes);
                for w in out.warnings {
                    if !warnings.contains(&w) {
                        warnings.push(w);
                    }
                }
            }
            Err(e) => return failed(e),
        }
    }

    let mut out = Vec::new();
    for (i, mut paths) in subs {
        paths.extend(holes.remove(&i).unwrap_or_default());
        let source = &objects[i];
        out.push(DesignObject {
            transform: affine::IDENTITY,
            kind: ObjectKind::Vector(VectorObject::new(paths)),
            // La forma paramétrica, el punto de inicio, los puentes y las copias virtuales dejan de valer.
            shape: None,
            start: None,
            manual_tabs: Vec::new(),
            array: None,
            ..source.clone()
        });
    }
    EdgeJointResult {
        objects: out,
        error: None,
        warnings,
    }
}

/// Pone la unión en la arista `a` (con el papel `role`) y la contraparte en `b`, si hay.
#[tauri::command(rename_all = "snake_case")]
pub fn apply_edge_joint(
    objects: Vec<DesignObject>,
    a: EdgeRef,
    b: Option<EdgeRef>,
    role: EdgeRole,
    params: EdgeJointParams,
) -> EdgeJointResult {
    run(&objects, &a, b.as_ref(), role, &params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlaku_core::{Point, Polyline, Rgb};
    use tlaku_doc::{ShapeParams, VectorObject};
    use tlaku_i18n::{Locale, with_locale};
    use tlaku_parts::edge_joints::{EdgeJointKind, contour_edges};

    fn rect_obj(id: &str, x: f64, y: f64, w: f64, h: f64) -> DesignObject {
        let poly = Polyline {
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(w, 0.0),
                Point::new(w, h),
                Point::new(0.0, h),
            ],
            closed: true,
        };
        DesignObject {
            id: id.into(),
            layer: Rgb(255, 0, 0),
            // Sin escala: el objeto está en (x, y) por su transform.
            transform: [1.0, 0.0, 0.0, 1.0, x, y],
            kind: ObjectKind::Vector(VectorObject::new(vec![BezPath::from(&poly)])),
            locked: false,
            hidden: false,
            group: Some("g".into()),
            priority: None,
            power_scale: None,
            shape: Some(ShapeParams::Rect {
                width: w,
                height: h,
                radius: 0.0,
            }),
            start: None,
            manual_tabs: Vec::new(),
            array: None,
        }
    }

    fn edge(object: &str, edge: usize) -> EdgeRef {
        EdgeRef {
            object: object.into(),
            subpath: 0,
            edge,
        }
    }

    fn bbox(o: &DesignObject) -> (f64, f64, f64, f64) {
        let b = o.curves()[0].bounds().unwrap();
        (b.min.x, b.min.y, b.max.x, b.max.y)
    }

    #[test]
    fn mates_two_objects_and_bakes_the_transform() {
        let a = rect_obj("a", 10.0, 5.0, 60.0, 40.0);
        let b = rect_obj("b", 70.0, 5.0, 60.0, 40.0);
        let objs = vec![a, b];
        let r = run(
            &objs,
            &edge("a", 1),
            Some(&edge("b", 3)),
            EdgeRole::Male,
            &EdgeJointParams::default(),
        );
        assert!(r.error.is_none(), "{:?}", r.error);
        assert_eq!(r.objects.len(), 2);
        for (o, src) in r.objects.iter().zip(&objs) {
            assert_eq!(o.id, src.id);
            assert_eq!(o.transform, affine::IDENTITY);
            assert_eq!(o.layer, src.layer);
            assert_eq!(o.group, src.group);
            assert!(o.shape.is_none(), "ya no es un rectángulo paramétrico");
        }
        // A sale hacia la derecha 3 mm (el grosor) y B conserva su caja.
        let (ax0, _, ax1, _) = bbox(&r.objects[0]);
        assert!(
            (ax0 - 10.0).abs() < 1e-9 && (ax1 - 73.0).abs() < 1e-9,
            "{ax0} {ax1}"
        );
        let (bx0, _, bx1, _) = bbox(&r.objects[1]);
        assert!((bx0 - 70.0).abs() < 1e-9 && (bx1 - 130.0).abs() < 1e-9);
    }

    #[test]
    fn one_object_only_returns_just_that_object() {
        let a = rect_obj("a", 0.0, 0.0, 60.0, 40.0);
        let c = rect_obj("c", 0.0, 100.0, 60.0, 40.0);
        let r = run(
            &[a, c],
            &edge("c", 0),
            None,
            EdgeRole::Female,
            &EdgeJointParams::default(),
        );
        assert!(r.error.is_none());
        assert_eq!(r.objects.len(), 1);
        assert_eq!(r.objects[0].id, "c");
    }

    #[test]
    fn two_edges_of_the_same_object() {
        let a = rect_obj("a", 0.0, 0.0, 60.0, 40.0);
        let r = run(
            &[a],
            &edge("a", 0),
            Some(&edge("a", 2)),
            EdgeRole::Male,
            &EdgeJointParams::default(),
        );
        assert!(r.error.is_none(), "{:?}", r.error);
        assert_eq!(r.objects.len(), 1);
        // Mismo objeto, misma arista: error.
        let a = rect_obj("a", 0.0, 0.0, 60.0, 40.0);
        let r = run(
            &[a],
            &edge("a", 0),
            Some(&edge("a", 0)),
            EdgeRole::Male,
            &EdgeJointParams::default(),
        );
        assert!(r.error.is_some() && r.objects.is_empty());
    }

    #[test]
    fn tab_slot_adds_the_slots_as_extra_contours() {
        let a = rect_obj("a", 0.0, 0.0, 60.0, 40.0);
        let b = rect_obj("b", 80.0, 0.0, 60.0, 40.0);
        let p = EdgeJointParams {
            kind: EdgeJointKind::TabSlot,
            ..EdgeJointParams::default()
        };
        let r = run(
            &[a, b],
            &edge("a", 1),
            Some(&edge("b", 3)),
            EdgeRole::Male,
            &p,
        );
        assert!(r.error.is_none(), "{:?}", r.error);
        let ObjectKind::Vector(v) = &r.objects[1].kind else {
            panic!("vectorial")
        };
        assert_eq!(v.paths.len(), 1 + 3, "contorno y tres ranuras");
    }

    #[test]
    fn errors_come_back_as_data_in_the_active_language() {
        let a = rect_obj("a", 0.0, 0.0, 60.0, 40.0);
        let b = rect_obj("b", 80.0, 0.0, 60.0, 50.0);
        let p = EdgeJointParams::default();
        // Longitudes distintas.
        let es = run(
            &[a.clone(), b.clone()],
            &edge("a", 1),
            Some(&edge("b", 3)),
            EdgeRole::Male,
            &p,
        );
        let es = es.error.expect("longitudes distintas");
        let en = with_locale(Locale::En, || {
            run(
                &[a.clone(), b.clone()],
                &edge("a", 1),
                Some(&edge("b", 3)),
                EdgeRole::Male,
                &p,
            )
            .error
            .unwrap()
        });
        assert_ne!(es.message, en.message);
        // Objeto que no existe, contorno que no existe, objeto bloqueado y texto.
        assert!(
            run(
                std::slice::from_ref(&a),
                &edge("z", 0),
                None,
                EdgeRole::Male,
                &p
            )
            .error
            .is_some()
        );
        let bad = EdgeRef {
            object: "a".into(),
            subpath: 3,
            edge: 0,
        };
        assert!(
            run(std::slice::from_ref(&a), &bad, None, EdgeRole::Male, &p)
                .error
                .is_some()
        );
        let mut locked = a.clone();
        locked.locked = true;
        let e = run(&[locked], &edge("a", 0), None, EdgeRole::Male, &p)
            .error
            .unwrap();
        assert!(e.message.contains("bloqueado"), "{e}");
        // Parámetros fuera de rango marcan su campo.
        let bad = EdgeJointParams { depth_mm: 0.0, ..p };
        let e = run(&[a], &edge("a", 0), None, EdgeRole::Male, &bad)
            .error
            .unwrap();
        assert_eq!(e.field.as_deref(), Some("depth_mm"));
    }

    #[test]
    fn holes_are_refused() {
        let mut a = rect_obj("a", 0.0, 0.0, 60.0, 40.0);
        let inner = Polyline {
            points: vec![
                Point::new(20.0, 10.0),
                Point::new(40.0, 10.0),
                Point::new(40.0, 30.0),
                Point::new(20.0, 30.0),
            ],
            closed: true,
        };
        if let ObjectKind::Vector(v) = &mut a.kind {
            v.paths.push(BezPath::from(&inner));
        }
        let hole = EdgeRef {
            object: "a".into(),
            subpath: 1,
            edge: 0,
        };
        let e = run(
            &[a.clone()],
            &hole,
            None,
            EdgeRole::Male,
            &EdgeJointParams::default(),
        )
        .error
        .unwrap();
        assert!(e.message.contains("hueco"), "{e}");
        // El contorno exterior sí admite la unión (los huecos no se tocan).
        let r = run(
            &[a],
            &edge("a", 1),
            None,
            EdgeRole::Male,
            &EdgeJointParams::default(),
        );
        assert!(r.error.is_none(), "{:?}", r.error);
    }

    /// La numeración de aristas es la que usa la interfaz (`edgeModel.ts`): el rectángulo
    /// `M L L L Z` tiene 0 abajo, 1 derecha, 2 arriba y 3 izquierda (el cierre). Con un
    /// `transform` se numera sobre las coordenadas de documento.
    #[test]
    fn edge_numbering_matches_the_interface() {
        let a = rect_obj("a", 10.0, 5.0, 60.0, 40.0);
        let sub = subpaths(&a).remove(0);
        let e = contour_edges(&sub).unwrap();
        let pts: Vec<[f64; 4]> = e
            .iter()
            .map(|e| [e.from.x, e.from.y, e.to.x, e.to.y])
            .collect();
        assert_eq!(
            pts,
            vec![
                [10.0, 5.0, 70.0, 5.0],
                [70.0, 5.0, 70.0, 45.0],
                [70.0, 45.0, 10.0, 45.0],
                [10.0, 45.0, 10.0, 5.0],
            ]
        );
    }
}
