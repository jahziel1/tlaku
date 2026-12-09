//! `import_svg_sandboxed` no lee los archivos que el SVG enlaza por ruta; `import_svg` sí.

use tlaku_svg::{import_svg, import_svg_sandboxed};

/// PNG de 1 x 1 píxel.
const PNG_1X1: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc, 0xcf, 0xc0, 0x50,
    0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn linked_svg(png: &std::path::Path) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><image x="0" y="0" width="10" height="10" href="{}"/></svg>"#,
        png.display()
    )
}

#[test]
fn linked_images_are_read_only_without_the_sandbox() {
    let dir = std::env::temp_dir().join(format!("tlaku-svg-sandbox-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("enlazada.png");
    std::fs::write(&png, PNG_1X1).unwrap();
    let svg = linked_svg(&png);

    let open = import_svg(svg.as_bytes(), 0.1).unwrap();
    assert_eq!(open.images.len(), 1, "usvg lee el archivo enlazado");
    let closed = import_svg_sandboxed(svg.as_bytes(), 0.1).unwrap();
    assert!(closed.images.is_empty(), "el modo aislado no lo lee");

    // Una imagen incrustada (`data:`) sí cuenta en los dos modos.
    let embedded = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><image x="0" y="0" width="10" height="10" href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="/></svg>"#;
    assert_eq!(
        import_svg_sandboxed(embedded.as_bytes(), 0.1)
            .unwrap()
            .images
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}
