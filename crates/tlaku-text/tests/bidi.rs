//! Texto de derecha a izquierda (hebreo, árabe) y kerning manual.
//!
//! `TlakuTest-Bidi.ttf` es una fuente sintética del proyecto (la genera `make_bidi_font.py`):
//! cada letra es un rectángulo de ancho y alto conocidos (con el em en 10 mm: alef hebrea 6x7,
//! bet 5x5, gimel 4x3; beh árabe con cuatro formas de alto 4, 4.5, 5 y 5.5; alef árabe 7 y 7.5;
//! a 5x5, b 5x7), así que el orden visual y la unión de letras se leen en las medidas.

use std::path::PathBuf;
use tlaku_core::bezpath::BezPath;
use tlaku_text::{
    Align, FontFeature, FontLibrary, KernGap, KernPair, TextDir, TextOutline, TextSpec,
    font_capabilities, outline,
};

const ALEF: &str = "\u{5d0}";
const BET: &str = "\u{5d1}";
const GIMEL: &str = "\u{5d2}";
const BEH: &str = "\u{628}";
const ALEF_AR: &str = "\u{627}";

fn lib() -> FontLibrary {
    let mut lib = FontLibrary::new();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/TlakuTest-Bidi.ttf");
    lib.load_font_file(&path)
        .expect("la fuente de prueba debe cargar");
    lib
}

fn spec(text: &str) -> TextSpec {
    TextSpec {
        text: text.into(),
        font_family: "Tlaku Bidi".into(),
        size_mm: 10.0,
        ..TextSpec::default()
    }
}

fn run(s: &TextSpec) -> TextOutline {
    outline(&lib(), s, None).expect("el texto debe convertirse")
}

/// Caja (x0, y0, x1, y1) de un glifo.
fn bx(path: &BezPath) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for line in path.flatten(0.01) {
        for p in line.points {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
    }
    (x0, y0, x1, y1)
}

/// Alto de cada glifo, en el orden en que salen (de izquierda a derecha en la página).
fn heights(o: &TextOutline) -> Vec<f64> {
    o.paths
        .iter()
        .map(|p| (bx(p).3 * 10.0).round() / 10.0)
        .collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

#[test]
fn hebrew_is_written_right_to_left() {
    // Orden lógico: alef, bet, gimel. En la página la alef queda a la derecha.
    let o = run(&spec(&format!("{ALEF}{BET}{GIMEL}")));
    assert_eq!(heights(&o), vec![3.0, 5.0, 7.0]);
    assert!(close(o.advance_mm, 15.0), "{}", o.advance_mm);
    let xs: Vec<f64> = o.paths.iter().map(|p| bx(p).0).collect();
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
    // La primera letra que se escribe (alef) cierra la línea por la derecha.
    assert!(
        close(bx(&o.paths[2]).2, 15.0 - 0.5),
        "{:?}",
        bx(&o.paths[2])
    );
}

#[test]
fn forced_direction_sets_the_base_of_mixed_text() {
    // "ab אג": con base automática (la primera letra fuerte es latina) el latín va a la izquierda;
    // con base derecha a izquierda va a la derecha. Cada tramo conserva su propio orden.
    let text = format!("ab {ALEF}{GIMEL}");
    let auto = run(&spec(&text));
    assert_eq!(heights(&auto), vec![5.0, 7.0, 3.0, 7.0]);
    let rtl = run(&TextSpec {
        direction: TextDir::Rtl,
        ..spec(&text)
    });
    assert_eq!(heights(&rtl), vec![3.0, 7.0, 5.0, 7.0]);
    let ltr = run(&TextSpec {
        direction: TextDir::Ltr,
        ..spec(&text)
    });
    assert_eq!(heights(&ltr), heights(&auto));
    // Texto solo latino: forzar RTL no invierte las letras.
    let latin = run(&TextSpec {
        direction: TextDir::Rtl,
        ..spec("ab")
    });
    assert_eq!(heights(&latin), vec![5.0, 7.0]);
}

#[test]
fn numbers_and_latin_keep_their_order_inside_hebrew() {
    // "אב 12": el número va a la izquierda y se lee de izquierda a derecha.
    let o = run(&spec(&format!("{ALEF}{BET} 12")));
    let widths: Vec<f64> = o.paths.iter().map(|p| bx(p).2 - bx(p).0).collect();
    assert_eq!(o.paths.len(), 4);
    assert!(close(widths[0], 2.0) && close(widths[1], 3.0), "{widths:?}");
    assert_eq!(heights(&o)[2..], [5.0, 7.0], "bet y alef, en ese orden");
    // Una palabra latina en medio de hebreo queda entera y en orden.
    let mixed = run(&spec(&format!("{ALEF} ab {BET}")));
    assert_eq!(heights(&mixed), vec![5.0, 5.0, 7.0, 7.0]);
}

#[test]
fn arabic_letters_join_with_the_right_forms() {
    // Una sola letra: forma aislada (alto 4).
    assert_eq!(heights(&run(&spec(BEH))), vec![4.0]);
    // Tres iguales: inicial a la derecha (4.5), media (5) y final a la izquierda (5.5).
    let o = run(&spec(&format!("{BEH}{BEH}{BEH}")));
    assert_eq!(heights(&o), vec![5.5, 5.0, 4.5]);
    // beh + alef: beh inicial (4.5) a la derecha y alef final (7.5) a su izquierda.
    let o = run(&spec(&format!("{BEH}{ALEF_AR}")));
    assert_eq!(heights(&o), vec![7.5, 4.5]);
    // Alef sola: forma aislada (7).
    assert_eq!(heights(&run(&spec(ALEF_AR))), vec![7.0]);
}

#[test]
fn brackets_are_mirrored_in_right_to_left_runs() {
    // En latín, "(" dibuja su barra a la izquierda de la celda (x 0.5 a 1.2 mm).
    let latin = run(&spec("("));
    assert!(
        close(bx(&latin.paths[0]).0, 0.5),
        "{:?}",
        bx(&latin.paths[0])
    );
    // Tras una letra hebrea el paréntesis va en un tramo RTL y se espeja: usa el glifo ")".
    let o = run(&spec(&format!("{ALEF}(")));
    let paren = bx(&o.paths[0]);
    assert!(close(paren.0, 1.8) && close(paren.2, 2.5), "{paren:?}");
}

#[test]
fn right_to_left_is_deterministic_and_aligns_like_any_text() {
    let s = spec(&format!("{ALEF}{BET}\n{GIMEL}"));
    assert_eq!(run(&s), run(&s));
    // Centrado: el bloque se reparte a ambos lados del origen.
    let centered = run(&TextSpec {
        align: Align::Center,
        ..s.clone()
    });
    let b = centered.bounds.unwrap();
    assert!(close(b.min.x, -5.0) && close(b.max.x, 5.0), "{b:?}");
    assert!(centered.warnings.is_empty(), "{:?}", centered.warnings);
}

#[test]
fn letter_spacing_on_arabic_warns_and_on_hebrew_does_not() {
    let arabic = run(&TextSpec {
        letter_spacing_mm: 1.0,
        ..spec(&format!("{BEH}{BEH}"))
    });
    assert_eq!(arabic.warnings.len(), 1, "{:?}", arabic.warnings);
    let hebrew = run(&TextSpec {
        letter_spacing_mm: 1.0,
        ..spec(&format!("{ALEF}{BET}"))
    });
    assert!(hebrew.warnings.is_empty());
    // Con espaciado el ancho crece una vez por hueco.
    assert!(
        close(hebrew.advance_mm, 11.0 + 1.0),
        "{}",
        hebrew.advance_mm
    );
}

#[test]
fn stylistic_sets_carry_the_name_the_font_gives_them() {
    let caps = font_capabilities(&lib(), &spec("")).unwrap();
    let ss01 = caps
        .features
        .iter()
        .find(|f| f.tag == "ss01")
        .expect("la fuente declara ss01");
    assert_eq!(ss01.name.as_deref(), Some("Tall A"));
    assert!(ss01.changes && ss01.sample.contains('a'), "{}", ss01.sample);
    // Las funciones que no son conjuntos estilísticos no traen nombre.
    let fina = caps.features.iter().find(|f| f.tag == "fina");
    assert!(fina.is_none_or(|f| f.name.is_none()));
    // Y la alternativa se aplica de verdad: la «a» pasa de 5 a 6 mm de alto.
    let with = run(&TextSpec {
        features: vec![FontFeature {
            tag: "ss01".into(),
            value: 1,
        }],
        ..spec("a")
    });
    assert_eq!(heights(&with), vec![6.0]);
    assert_eq!(heights(&run(&spec("a"))), vec![5.0]);
}

fn pair(p: &str, value: f64) -> KernPair {
    KernPair {
        pair: p.into(),
        value,
    }
}

fn gap(index: u32, value: f64) -> KernGap {
    KernGap { index, value }
}

#[test]
fn kerning_by_pair_applies_to_every_occurrence() {
    let base = run(&spec("abab"));
    assert!(close(base.advance_mm, 20.0));
    // +100 milésimas de em = 1 mm por cada "ab" (hay dos); "ba" no se toca.
    let kerned = run(&TextSpec {
        kern_pairs: vec![pair("ab", 100.0)],
        ..spec("abab")
    });
    assert!(close(kerned.advance_mm, 22.0), "{}", kerned.advance_mm);
    // Negativo acerca las letras; el tamaño lo escala (em).
    let tighter = run(&TextSpec {
        size_mm: 20.0,
        kern_pairs: vec![pair("ab", -50.0)],
        ..spec("ab")
    });
    assert!(
        close(tighter.advance_mm, 20.0 - 1.0),
        "{}",
        tighter.advance_mm
    );
}

#[test]
fn kerning_by_gap_moves_only_that_letter_and_wins_over_the_pair() {
    let base = run(&spec("abab"));
    let one = run(&TextSpec {
        kern_gaps: vec![gap(2, 200.0)],
        ..spec("abab")
    });
    // Solo se ensancha el hueco entre la segunda "b" y la segunda "a" (índice 2).
    let dx: Vec<f64> = one
        .paths
        .iter()
        .zip(&base.paths)
        .map(|(a, b)| bx(a).0 - bx(b).0)
        .collect();
    assert!(dx[0].abs() < 1e-9 && dx[1].abs() < 1e-9, "{dx:?}");
    assert!(close(dx[2], 2.0) && close(dx[3], 2.0), "{dx:?}");
    // El ajuste del hueco manda sobre la regla del par ("ab" en el hueco 1).
    let both = run(&TextSpec {
        kern_pairs: vec![pair("ab", 100.0)],
        kern_gaps: vec![gap(1, 0.0)],
        ..spec("ab")
    });
    assert!(close(both.advance_mm, 10.0), "{}", both.advance_mm);
}

#[test]
fn kerning_indices_count_the_whole_text() {
    // "ab\nab": los índices son a0 b1 salto2 a3 b4; el hueco 4 es el de la segunda línea.
    let base = run(&spec("ab\nab"));
    let k = run(&TextSpec {
        kern_gaps: vec![gap(4, 300.0)],
        ..spec("ab\nab")
    });
    let dx = |i: usize| bx(&k.paths[i]).0 - bx(&base.paths[i]).0;
    assert!(dx(0).abs() < 1e-9 && dx(1).abs() < 1e-9 && dx(2).abs() < 1e-9);
    assert!(close(dx(3), 3.0), "{}", dx(3));
    // Un índice fuera del texto o sobre el primer carácter de una línea no hace nada.
    let none = run(&TextSpec {
        kern_gaps: vec![gap(0, 500.0), gap(3, 500.0), gap(99, 500.0)],
        ..spec("ab\nab")
    });
    assert_eq!(none.paths, base.paths);
}

#[test]
fn kerning_works_in_right_to_left_text() {
    // "אב": el hueco entre ambas se ensancha 1 mm; la alef (a la derecha) se desplaza, la bet no.
    let base = run(&spec(&format!("{ALEF}{BET}")));
    let k = run(&TextSpec {
        kern_gaps: vec![gap(1, 100.0)],
        ..spec(&format!("{ALEF}{BET}"))
    });
    assert!(close(k.advance_mm, base.advance_mm + 1.0));
    let dx = |i: usize| bx(&k.paths[i]).0 - bx(&base.paths[i]).0;
    assert!(dx(0).abs() < 1e-9, "la bet queda en su sitio");
    assert!(close(dx(1), 1.0), "la alef se aleja: {}", dx(1));
}

#[test]
fn kerning_rejects_non_finite_values_and_ignores_malformed_pairs() {
    let bad = TextSpec {
        kern_gaps: vec![gap(1, f64::NAN)],
        ..spec("ab")
    };
    assert!(outline(&lib(), &bad, None).is_err());
    // Un par que no tiene dos caracteres se ignora.
    let odd = run(&TextSpec {
        kern_pairs: vec![pair("abc", 500.0), pair("a", 500.0)],
        ..spec("ab")
    });
    assert!(close(odd.advance_mm, 10.0));
}

#[test]
fn defaults_leave_left_to_right_text_unchanged() {
    let plain = run(&spec("abab"));
    let explicit = run(&TextSpec {
        direction: TextDir::Ltr,
        kern_pairs: vec![],
        kern_gaps: vec![],
        ..spec("abab")
    });
    assert_eq!(plain, explicit);
}
