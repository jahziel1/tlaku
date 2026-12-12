//! Texto bidireccional: orden visual de los tramos de una línea (algoritmo Unicode UAX #9, con
//! `unicode-bidi`). El motor de forma (`harfrust`) da forma a cada tramo por separado con su
//! dirección explícita; aquí solo se decide cuáles son los tramos y en qué orden se dibujan.

use crate::spec::TextDir;
use std::ops::Range;
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

/// Un tramo de una línea con una sola dirección.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    /// Posición en bytes dentro de la línea.
    pub range: Range<usize>,
    /// El tramo se escribe de derecha a izquierda.
    pub rtl: bool,
}

/// ¿Hay algún carácter que se escriba de derecha a izquierda (hebreo, árabe...)?
pub(crate) fn has_rtl_chars(line: &str) -> bool {
    line.chars().any(|c| {
        matches!(
            bidi_class(c),
            BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
        )
    })
}

/// ¿Hay escritura árabe (cursiva: separar las letras la rompe)?
pub(crate) fn has_arabic(line: &str) -> bool {
    line.chars().any(|c| bidi_class(c) == BidiClass::AL)
}

/// Tramos de `line` en orden visual (de izquierda a derecha en la página). Una línea sin
/// escritura de derecha a izquierda y con dirección `Auto` o `Ltr` es un solo tramo, igual que
/// antes de existir el soporte bidireccional.
pub(crate) fn visual_runs(line: &str, dir: TextDir) -> Vec<Run> {
    if line.is_empty() {
        return Vec::new();
    }
    if dir != TextDir::Rtl && !has_rtl_chars(line) {
        return vec![Run {
            range: 0..line.len(),
            rtl: false,
        }];
    }
    let level = match dir {
        TextDir::Auto => None,
        TextDir::Ltr => Some(Level::ltr()),
        TextDir::Rtl => Some(Level::rtl()),
    };
    let info = BidiInfo::new(line, level);
    let mut out = Vec::new();
    for para in &info.paragraphs {
        let (levels, runs) = info.visual_runs(para, para.range.clone());
        for range in runs {
            let rtl = levels[range.start].is_rtl();
            out.push(Run { range, rtl });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_is_one_run() {
        assert_eq!(
            visual_runs("Hola mundo", TextDir::Auto),
            vec![Run {
                range: 0..10,
                rtl: false
            }]
        );
    }

    #[test]
    fn hebrew_with_digits_reorders() {
        // Hebreo (2 bytes por letra) + espacio + "12": el número queda a la izquierda.
        let line = "\u{5d0}\u{5d1} 12";
        let runs = visual_runs(line, TextDir::Auto);
        assert_eq!(runs.len(), 2);
        assert!(!runs[0].rtl && &line[runs[0].range.clone()] == "12");
        assert!(runs[1].rtl && &line[runs[1].range.clone()] == "\u{5d0}\u{5d1} ");
    }

    #[test]
    fn forced_rtl_keeps_latin_runs_left_to_right() {
        // Con base RTL, un tramo latino sigue escribiéndose de izquierda a derecha.
        let runs = visual_runs("ab", TextDir::Rtl);
        assert_eq!(runs.len(), 1);
        assert!(!runs[0].rtl);
    }
}
