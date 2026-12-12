use super::*;
use crate::boxes::build_panels;
use crate::part::bounds_of;
use crate::testutil::{crossings, inside};

fn part<'a>(g: &'a Generated, key: &str) -> &'a Part {
    g.parts
        .iter()
        .find(|p| p.key == key)
        .unwrap_or_else(|| panic!("falta la pieza {key}"))
}

fn keys(g: &Generated) -> Vec<&str> {
    g.parts.iter().map(|p| p.key.as_str()).collect()
}

fn area(p: &Part) -> f64 {
    p.cuts.iter().map(signed_area).sum()
}

#[test]
fn default_tray_is_an_open_box() {
    let g = tray_parts(&TrayParams::default()).unwrap();
    assert_eq!(keys(&g), ["front", "back", "left", "right", "bottom"]);
    let (front, left, bottom) = (part(&g, "front"), part(&g, "left"), part(&g, "bottom"));
    assert!((front.width - 120.0).abs() < 1e-9 && (front.height - 30.0).abs() < 1e-9);
    assert!((left.width - 90.0).abs() < 1e-9 && (left.height - 30.0).abs() < 1e-9);
    assert!((bottom.width - 120.0).abs() < 1e-9 && (bottom.height - 90.0).abs() < 1e-9);
    // Los mismos contornos que la caja abierta con esas medidas.
    let boxed = crate::boxes::box_parts(&BoxParams {
        kind: crate::boxes::BoxKind::Open,
        width_mm: 120.0,
        depth_mm: 90.0,
        height_mm: 30.0,
        ..BoxParams::default()
    })
    .unwrap();
    for (a, b) in g.parts.iter().zip(&boxed.parts) {
        assert_eq!(a.cuts, b.cuts, "{}", a.key);
    }
}

#[test]
fn notch_handles_cut_two_sides_with_rounded_bottom() {
    let plain = tray_parts(&TrayParams::default()).unwrap();
    let p = TrayParams {
        handle: Handle::Notch,
        handle_width_mm: 30.0,
        handle_depth_mm: 12.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    for key in ["left", "right"] {
        let (a, b) = (part(&g, key), part(&plain, key));
        // Misma caja envolvente: la muesca no cambia las medidas.
        assert!((a.width - b.width).abs() < 1e-9 && (a.height - b.height).abs() < 1e-9);
        assert_eq!(crossings(&a.cuts), 0, "{key} se cruza");
        let cx = a.width / 2.0;
        // Dentro de la muesca no hay material; justo debajo y a los lados sí.
        assert!(!inside(&a.cuts, cx, a.height - 1.0));
        assert!(!inside(&a.cuts, cx, a.height - 11.5));
        assert!(!inside(&a.cuts, cx - 14.5, a.height - 1.0));
        assert!(inside(&a.cuts, cx, a.height - 12.5));
        assert!(inside(&a.cuts, cx - 15.5, a.height - 1.0));
        // Fondo redondeado: radio 12 < 15, así que las esquinas bajas quedan con material.
        assert!(inside(&a.cuts, cx - 14.9, a.height - 11.9));
        // Área quitada: algo menos que 30 x 12 por las esquinas redondas.
        let removed = area(b) - area(a);
        let r = 12.0_f64;
        let rect = 30.0 * 12.0 - (4.0 - std::f64::consts::PI) * r * r * 0.5;
        assert!(
            (removed - rect).abs() < 6.0,
            "{key}: quitó {removed}, esperado {rect}"
        );
    }
    // Frente, trasero y base no cambian.
    for key in ["front", "back", "bottom"] {
        assert_eq!(part(&g, key).cuts, part(&plain, key).cuts, "{key}");
    }
}

#[test]
fn hole_handles_are_closed_pills_inside_the_walls() {
    let p = TrayParams {
        handle: Handle::Hole,
        handle_width_mm: 30.0,
        handle_depth_mm: 10.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    for key in ["left", "right"] {
        let a = part(&g, key);
        assert_eq!(a.cuts.len(), 2, "contorno y ojal");
        assert_eq!(crossings(&a.cuts), 0);
        let cx = a.width / 2.0;
        // Ojal: su borde alto a 6 mm del borde superior (el mayor de 2T y 5) y 10 mm de alto.
        assert!(!inside(&a.cuts, cx, a.height - 11.0));
        assert!(inside(&a.cuts, cx, a.height - 2.0));
        assert!(inside(&a.cuts, cx, a.height - 17.0));
        assert!(!inside(&a.cuts, cx + 14.0, a.height - 11.0));
        assert!(inside(&a.cuts, cx + 15.5, a.height - 11.0));
    }
}

#[test]
fn handle_validation_names_the_field() {
    let f = |p: TrayParams| tray_parts(&p).err().and_then(|e| e.field);
    let base = TrayParams {
        handle: Handle::Notch,
        ..TrayParams::default()
    };
    assert_eq!(
        f(TrayParams {
            handle_width_mm: 90.0,
            ..base.clone()
        })
        .as_deref(),
        Some("handle_width_mm")
    );
    assert_eq!(
        f(TrayParams {
            handle_depth_mm: 40.0,
            ..base.clone()
        })
        .as_deref(),
        Some("handle_depth_mm")
    );
    assert_eq!(
        f(TrayParams {
            handle_depth_mm: 1.0,
            ..base.clone()
        })
        .as_deref(),
        Some("handle_depth_mm")
    );
    assert_eq!(
        f(TrayParams {
            thickness_mm: -1.0,
            ..base
        })
        .as_deref(),
        Some("thickness_mm")
    );
}

#[test]
fn drawer_front_covers_the_opening_and_carries_the_handle() {
    let p = TrayParams {
        kind: TrayKind::Drawer,
        front_overlap_mm: 8.0,
        handle: Handle::Hole,
        handle_width_mm: 30.0,
        handle_depth_mm: 10.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    assert_eq!(
        keys(&g),
        ["front", "back", "left", "right", "bottom", "drawer_front"]
    );
    let plate = part(&g, "drawer_front");
    assert!((plate.width - 136.0).abs() < 1e-9 && (plate.height - 46.0).abs() < 1e-9);
    // Ojal en el frente y el mismo ojal, desplazado, en la pared que queda detrás.
    // El ojal queda entero dentro de la pared: 6 mm bajo su borde (46 - 8 - 6 = 32 en el frente).
    let (cx, cy) = (68.0, 32.0 - 5.0);
    assert!(!inside(&plate.cuts, cx, cy));
    assert!(inside(&plate.cuts, cx, cy + 8.0));
    let wall = part(&g, "front");
    assert!(!inside(&wall.cuts, cx - 8.0, cy - 8.0));
    assert!(inside(&wall.cuts, cx - 8.0, cy - 8.0 + 8.0));
    assert!(g.warnings.iter().any(|w| w.contains("136.0")));
}

#[test]
fn drawer_notch_goes_through_the_front_wall_when_deeper_than_the_overhang() {
    let p = TrayParams {
        kind: TrayKind::Drawer,
        front_overlap_mm: 4.0,
        handle: Handle::Notch,
        handle_width_mm: 30.0,
        handle_depth_mm: 14.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    let plate = part(&g, "drawer_front");
    let cx = plate.width / 2.0;
    assert!(!inside(&plate.cuts, cx, plate.height - 12.0));
    assert!(inside(&plate.cuts, cx, plate.height - 15.0));
    // En la pared: baja 14 - 4 = 10 mm desde su borde.
    let wall = part(&g, "front");
    let wx = wall.width / 2.0;
    assert!(!inside(&wall.cuts, wx, wall.height - 8.0));
    assert!(inside(&wall.cuts, wx, wall.height - 11.0));
    assert_eq!(crossings(&wall.cuts), 0);
    assert_eq!(crossings(&plate.cuts), 0);
}

#[test]
fn shallow_notch_does_not_touch_the_front_wall() {
    let p = TrayParams {
        kind: TrayKind::Drawer,
        front_overlap_mm: 10.0,
        handle: Handle::Notch,
        handle_depth_mm: 8.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    let plain = tray_parts(&TrayParams::default()).unwrap();
    assert_eq!(part(&g, "front").cuts, part(&plain, "front").cuts);
}

#[test]
fn outer_case_holds_the_drawer_with_the_requested_clearance() {
    let p = TrayParams {
        kind: TrayKind::DrawerCase,
        drawer_clearance_mm: 0.6,
        front_overlap_mm: 8.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    let ks = keys(&g);
    for k in [
        "drawer_front",
        "case_bottom",
        "case_top",
        "case_left",
        "case_right",
        "case_back",
    ] {
        assert!(ks.contains(&k), "{k}");
    }
    let t = 3.0;
    let (w, d, h, c) = (120.0, 90.0, 30.0, 0.6);
    // Interior de la caja = cajón + 2 c; exterior = interior + dos grosores (y uno de fondo).
    let (cw, ch, cd) = (w + 2.0 * c + 2.0 * t, h + 2.0 * c + 2.0 * t, d + c + t);
    let back = part(&g, "case_back");
    assert!((back.width - cw).abs() < 1e-9 && (back.height - ch).abs() < 1e-9);
    for k in ["case_bottom", "case_top"] {
        let s = part(&g, k);
        assert!(
            (s.width - cw).abs() < 1e-9 && (s.height - cd).abs() < 1e-9,
            "{k}"
        );
    }
    for k in ["case_left", "case_right"] {
        let s = part(&g, k);
        assert!(
            (s.width - ch).abs() < 1e-9 && (s.height - cd).abs() < 1e-9,
            "{k}"
        );
    }
    // La cavidad de la caja es la que da la caja abierta de dientes: el hueco del cajón
    // `w x h x d` cabe con `c` por lado. Se comprueba con la geometría 3D de esa caja.
    let case = BoxParams {
        kind: crate::boxes::BoxKind::Open,
        dims: Dims::Inner,
        width_mm: w + 2.0 * c,
        depth_mm: h + 2.0 * c,
        height_mm: d + c,
        ..BoxParams::default()
    };
    let (s, _, _) = build_panels(&case).unwrap();
    assert!((s.w - 2.0 * t - (w + 2.0 * c)).abs() < 1e-9);
    assert!((s.d - 2.0 * t - (h + 2.0 * c)).abs() < 1e-9);
    assert!((s.h - t - (d + c)).abs() < 1e-9);
    assert!(g.warnings.iter().any(|m| m.contains("0.6")));
}

#[test]
fn front_that_does_not_cover_the_gap_warns() {
    let p = TrayParams {
        kind: TrayKind::DrawerCase,
        drawer_clearance_mm: 2.0,
        front_overlap_mm: 3.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    assert!(g.warnings.iter().any(|w| w.contains("2 mm")));
}

#[test]
fn inner_dimensions_give_the_requested_cavity() {
    let p = TrayParams {
        dims: Dims::Inner,
        width_mm: 100.0,
        depth_mm: 80.0,
        height_mm: 20.0,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    let front = part(&g, "front");
    assert!((front.width - 106.0).abs() < 1e-9 && (front.height - 23.0).abs() < 1e-9);
    let all: Vec<_> = g.parts.iter().flat_map(|p| &p.cuts).collect();
    assert!(bounds_of(all.into_iter()).is_some());
}

#[test]
fn old_saves_and_partial_parameters_still_load() {
    let r = crate::generate("tray", &serde_json::json!({"kind": "drawer"}), None, 5.0).unwrap();
    assert!(r.error.is_none());
    assert_eq!(r.parts.len(), 6);
    let r = crate::generate("tray", &serde_json::json!({"handle": "notch"}), None, 5.0).unwrap();
    assert!(r.error.is_none());
}

// ---- Divisores dentro de la bandeja y guías del cajón ----

fn with_dividers(p: TrayParams) -> TrayParams {
    TrayParams {
        dividers_x: 2,
        dividers_y: 1,
        ..p
    }
}

#[test]
fn tray_dividers_are_the_ones_of_the_open_box() {
    let p = with_dividers(TrayParams::default());
    let g = tray_parts(&p).unwrap();
    let ks = keys(&g);
    for k in ["divider_x1", "divider_x2", "divider_y1"] {
        assert!(ks.contains(&k), "{k} en {ks:?}");
    }
    assert_eq!(g.parts.len(), 5 + 3);
    // Mismos contornos que la caja abierta con los mismos divisores (paredes con ranuras incluidas).
    let boxed = crate::boxes::box_parts(&BoxParams {
        kind: crate::boxes::BoxKind::Open,
        width_mm: 120.0,
        depth_mm: 90.0,
        height_mm: 30.0,
        dividers_x: 2,
        dividers_y: 1,
        ..BoxParams::default()
    })
    .unwrap();
    assert_eq!(g.parts.len(), boxed.parts.len());
    for (a, b) in g.parts.iter().zip(&boxed.parts) {
        assert_eq!(a.key, b.key);
        assert_eq!(a.cuts, b.cuts, "{}", a.key);
    }
    // Las paredes y la base llevan las ranuras de las pestañas (agujeros de más).
    let plain = tray_parts(&TrayParams::default()).unwrap();
    for key in ["front", "back", "left", "right", "bottom"] {
        assert!(
            part(&g, key).cuts.len() > part(&plain, key).cuts.len(),
            "{key} sin ranuras"
        );
    }
}

#[test]
fn tray_dividers_follow_the_inner_dimensions_and_loose_joint() {
    // Medidas interiores: el divisor mide el hueco, no el exterior.
    let p = TrayParams {
        dims: Dims::Inner,
        width_mm: 100.0,
        depth_mm: 80.0,
        height_mm: 20.0,
        dividers_x: 1,
        divider_joint: DividerJoint::Loose,
        divider_clearance_mm: 0.3,
        ..TrayParams::default()
    };
    let g = tray_parts(&p).unwrap();
    let d = part(&g, "divider_x1");
    // Largo = fondo interior menos el juego; alto = hueco desde la base hasta el borde, menos el juego.
    assert!((d.width - (80.0 - 0.3)).abs() < 1e-9, "{}", d.width);
    assert!((d.height - (20.0 - 0.3)).abs() < 1e-9, "{}", d.height);
    // Sueltos: las paredes no llevan ranuras.
    let plain = tray_parts(&TrayParams {
        dividers_x: 0,
        ..p.clone()
    })
    .unwrap();
    assert_eq!(part(&g, "left").cuts, part(&plain, "left").cuts);
}

#[test]
fn dividers_work_in_drawers_and_cases() {
    for kind in [TrayKind::Drawer, TrayKind::DrawerCase] {
        let g = tray_parts(&with_dividers(TrayParams {
            kind,
            ..TrayParams::default()
        }))
        .unwrap();
        assert!(keys(&g).contains(&"divider_y1"), "{kind:?}");
        assert!(keys(&g).contains(&"drawer_front"));
    }
}

#[test]
fn a_handle_that_falls_on_a_divider_slot_is_reported() {
    // Un divisor perpendicular a Y cae en el centro de los laterales, justo donde va el asa.
    let e = tray_parts(&TrayParams {
        dividers_y: 1,
        handle: Handle::Notch,
        ..TrayParams::default()
    })
    .expect_err("choca");
    assert_eq!(e.field.as_deref(), Some("handle_width_mm"));
    // Un divisor perpendicular a X no toca los laterales: el asa cabe.
    let g = tray_parts(&TrayParams {
        dividers_x: 2,
        handle: Handle::Notch,
        ..TrayParams::default()
    })
    .unwrap();
    assert!(g.warnings.iter().all(|w| !w.contains("omitió")));
    // En el cajón el asa va en la pared frontal: un divisor de X al centro la bloquea.
    let e = tray_parts(&TrayParams {
        kind: TrayKind::Drawer,
        dividers_x: 1,
        handle: Handle::Hole,
        ..TrayParams::default()
    })
    .expect_err("choca");
    assert_eq!(e.field.as_deref(), Some("handle_width_mm"));
    // Sin asa o con un asa angosta fuera del divisor no hay problema.
    assert!(
        tray_parts(&TrayParams {
            kind: TrayKind::Drawer,
            dividers_x: 1,
            ..TrayParams::default()
        })
        .is_ok()
    );
}

fn guided() -> TrayParams {
    TrayParams {
        kind: TrayKind::DrawerCase,
        guides: Guides::Rails,
        drawer_clearance_mm: 0.5,
        front_overlap_mm: 8.0,
        ..TrayParams::default()
    }
}

#[test]
fn guides_widen_the_case_by_one_thickness_per_side() {
    let (t, c) = (3.0, 0.5);
    let plain = tray_parts(&TrayParams {
        guides: Guides::None,
        ..guided()
    })
    .unwrap();
    let g = tray_parts(&guided()).unwrap();
    for k in ["case_bottom", "case_top", "case_back"] {
        let (a, b) = (part(&g, k), part(&plain, k));
        assert!((a.width - b.width - 2.0 * t).abs() < 1e-9, "{k}");
        assert!((a.height - b.height).abs() < 1e-9, "{k}");
    }
    for k in ["case_left", "case_right"] {
        let (a, b) = (part(&g, k), part(&plain, k));
        assert!((a.width - b.width).abs() < 1e-9 && (a.height - b.height).abs() < 1e-9);
    }
    // Interior de la caja = cajón + 2 (juego + grosor de guía); el cajón no cambia.
    let back = part(&g, "case_back");
    assert!((back.width - (120.0 + 2.0 * (c + t) + 2.0 * t)).abs() < 1e-9);
    for k in ["front", "back", "left", "right", "bottom"] {
        assert_eq!(part(&g, k).cuts, part(&plain, k).cuts, "{k}");
    }
}

#[test]
fn runners_ride_in_the_channel_between_the_rails_with_the_requested_clearance() {
    let p = TrayParams {
        guide_height_mm: 5.0,
        guide_clearance_mm: 0.4,
        ..guided()
    };
    let g = tray_parts(&p).unwrap();
    let (t, c, gh, gc) = (3.0, 0.5, 5.0, 0.4);
    let sizes = p.body().sizes().unwrap();
    let l = guide_layout(&p, &sizes).unwrap();
    // Seis tiras: dos correderas y cuatro rieles, todas del alto de guía.
    let runners: Vec<_> = g
        .parts
        .iter()
        .filter(|q| q.key.starts_with("guide_runner"))
        .collect();
    let rails: Vec<_> = g
        .parts
        .iter()
        .filter(|q| q.key.starts_with("guide_rail"))
        .collect();
    assert_eq!((runners.len(), rails.len()), (2, 4));
    for q in runners.iter().chain(&rails) {
        assert!((q.height - gh).abs() < 1e-9, "{}", q.key);
        assert_eq!(crossings(&q.cuts), 0);
    }
    assert!((runners[0].width - (90.0 - 2.0 * t)).abs() < 1e-9);
    assert!((rails[0].width - (90.0 + c)).abs() < 1e-9);
    // El canal mide la corredera más el juego, y la corredera queda centrada en él.
    let (lower_top, upper_bottom) = (l.lower + gh, l.upper);
    assert!((upper_bottom - lower_top - (gh + gc)).abs() < 1e-9);
    let channel_mid = (lower_top + upper_bottom) / 2.0;
    // Altura de la corredera en la caja = juego bajo el cajón + altura sobre su base.
    let runner_mid = c + l.runner_z + gh / 2.0;
    assert!((channel_mid - runner_mid).abs() < 1e-9);
    assert!((runner_mid - lower_top - gc / 2.0 - gh / 2.0).abs() < 1e-9);
    // Los rieles caben dentro de la caja (con material hasta la tapa y la base).
    let inner_h = sizes.h + 2.0 * c;
    assert!(l.lower > 0.0 && l.upper + gh < inner_h);
    // El aviso dice dónde pegarlos.
    assert!(g.warnings.iter().any(|w| w.contains("5.4")));
}

#[test]
fn guides_report_what_does_not_fit_and_only_apply_to_the_case() {
    let e = tray_parts(&TrayParams {
        guide_height_mm: 15.0,
        ..guided()
    })
    .expect_err("no cabe");
    assert_eq!(e.field.as_deref(), Some("guide_height_mm"));
    // Las guías solo cuentan con caja exterior: un cajón suelto no cambia.
    let drawer = tray_parts(&TrayParams {
        kind: TrayKind::Drawer,
        guides: Guides::Rails,
        ..TrayParams::default()
    })
    .unwrap();
    assert!(drawer.parts.iter().all(|q| !q.key.starts_with("guide_")));
    // El frente tiene que tapar el juego más el grosor de las guías.
    let g = tray_parts(&TrayParams {
        front_overlap_mm: 4.0,
        ..guided()
    })
    .unwrap();
    assert!(g.warnings.iter().any(|w| w.contains("3.5")));
    // Sin guías no hay piezas de guía.
    let g = tray_parts(&TrayParams {
        guides: Guides::None,
        ..guided()
    })
    .unwrap();
    assert!(g.parts.iter().all(|q| !q.key.starts_with("guide_")));
}
