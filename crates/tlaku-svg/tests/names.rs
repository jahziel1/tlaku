//! Nombres de los elementos del SVG (`id`, `inkscape:label`, `<title>`) en cada curva importada.

use tlaku_svg::import_svg;

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
  width="100mm" height="50mm" viewBox="0 0 100 50">
  <g id="estados">
    <path id="MX-JAL" inkscape:label="Jalisco" d="M0 0H10V10H0Z" fill="#ff0000"/>
    <path id="MX-COL" d="M20 0H30V10H20Z" fill="#ff0000"><title>Colima</title></path>
    <path id="MX-NAY" d="M40 0H50V10H40Z M60 0H70V10H60Z" fill="#ff0000"/>
  </g>
  <g id="isla" inkscape:label="Isla grupo"><rect x="0" y="20" width="5" height="5" fill="#ff0000"/></g>
  <rect x="80" y="30" width="5" height="5" fill="#ff0000"/>
</svg>"##;

#[test]
fn curves_carry_the_element_and_its_name() {
    let doc = import_svg(SVG.as_bytes(), 0.05).unwrap();
    let info: Vec<(usize, Option<&str>)> = doc
        .curves
        .iter()
        .map(|c| (c.element, c.name.as_deref()))
        .collect();
    // Etiqueta > título > id; un elemento sin nada hereda el nombre de su grupo; sin grupo, `None`.
    assert_eq!(info.len(), 6, "{info:?}");
    assert_eq!(info[0].1, Some("Jalisco"));
    assert_eq!(info[1].1, Some("Colima"));
    assert_eq!(info[2].1, Some("MX-NAY"));
    assert_eq!(info[3].1, Some("MX-NAY"));
    assert_eq!(info[4].1, Some("Isla grupo"));
    assert_eq!(info[5].1, None);
    // Los dos subtrayectos del mismo `<path>` comparten número de elemento; los demás, no.
    assert_eq!(info[2].0, info[3].0);
    let mut elements: Vec<usize> = info.iter().map(|i| i.0).collect();
    elements.dedup();
    assert_eq!(elements.len(), 5);
}
