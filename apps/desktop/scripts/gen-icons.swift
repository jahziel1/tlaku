// Genera los iconos PNG de la PWA a partir de la geometría de public/favicon.svg (ícono propio de Tlaku).
// Usa solo AppKit, que ya viene en macOS; no hay que instalar nada:
//
//   swift apps/desktop/scripts/gen-icons.swift apps/desktop/public/icons
//
// Salida: icon-192.png, icon-512.png (esquinas redondeadas, como el favicon), icon-maskable-512.png
// (a sangre, con la T dentro de la zona segura del 80 %) y apple-touch-icon.png (180, a sangre: iOS redondea).
import AppKit

let plate = NSColor(srgbRed: 0x15 / 255, green: 0x19 / 255, blue: 0x20 / 255, alpha: 1)
let stroke = NSColor(srgbRed: 0x3b / 255, green: 0x46 / 255, blue: 0x55 / 255, alpha: 1)
let ink = NSColor(srgbRed: 0xe9 / 255, green: 0xed / 255, blue: 0xf3 / 255, alpha: 1)
let beam = NSColor(srgbRed: 0x87 / 255, green: 0x93 / 255, blue: 0xff / 255, alpha: 1)

enum Kind { case rounded, bleed }

/// Dibuja el glifo en un lienzo de 1024 x 1024 con el eje Y hacia abajo (como el SVG).
func glyph(scale k: CGFloat) {
    // Se centra el glifo (x 236..788, y 238..888 en el SVG) y se escala alrededor de su centro.
    let cx: CGFloat = 512, cy: CGFloat = 563
    let t = NSAffineTransform()
    t.translateX(by: 512, yBy: 512)
    t.scaleX(by: k, yBy: k)
    t.translateX(by: -cx, yBy: -cy)
    t.concat()
    ink.setFill()
    NSBezierPath(roundedRect: NSRect(x: 236, y: 238, width: 552, height: 132), xRadius: 30, yRadius: 30).fill()
    beam.setFill()
    NSRect(x: 452, y: 370, width: 120, height: 270).fill()
    beam.setStroke()
    let ring = NSBezierPath(ovalIn: NSRect(x: 362, y: 588, width: 300, height: 300))
    ring.lineWidth = 40
    ring.stroke()
    ink.setFill()
    NSBezierPath(ovalIn: NSRect(x: 438, y: 664, width: 148, height: 148)).fill()
}

func render(size: Int, kind: Kind, to url: URL) throws {
    guard let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
    else { throw NSError(domain: "icons", code: 1) }
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    guard let ctx = NSGraphicsContext(bitmapImageRep: rep) else { throw NSError(domain: "icons", code: 2) }
    NSGraphicsContext.current = ctx
    ctx.imageInterpolation = .high
    ctx.shouldAntialias = true
    // Eje Y hacia abajo y lienzo de 1024.
    let flip = NSAffineTransform()
    flip.translateX(by: 0, yBy: CGFloat(size))
    flip.scaleX(by: CGFloat(size) / 1024, yBy: -CGFloat(size) / 1024)
    flip.concat()
    switch kind {
    case .rounded:
        // Como el favicon: placa 64..960 con trazo; se recorta el margen de 64 para llenar el lienzo.
        let crop = NSAffineTransform()
        crop.scaleX(by: 1024 / 896, yBy: 1024 / 896)
        crop.translateX(by: -64, yBy: -64)
        crop.concat()
        plate.setFill()
        NSBezierPath(roundedRect: NSRect(x: 64, y: 64, width: 896, height: 896), xRadius: 200, yRadius: 200).fill()
        stroke.setStroke()
        let edge = NSBezierPath(roundedRect: NSRect(x: 64, y: 64, width: 896, height: 896), xRadius: 200, yRadius: 200)
        edge.lineWidth = 12
        edge.stroke()
        glyph(scale: 1)
    case .bleed:
        plate.setFill()
        NSRect(x: 0, y: 0, width: 1024, height: 1024).fill()
        // La esquina más lejana del glifo queda a ~426 del centro: k deja eso dentro del círculo del 40 %.
        glyph(scale: 0.4 * 1024 / 426)
    }
    guard let png = rep.representation(using: .png, properties: [:]) else { throw NSError(domain: "icons", code: 3) }
    try png.write(to: url)
}

let args = CommandLine.arguments
guard args.count == 2 else {
    FileHandle.standardError.write(Data("uso: swift gen-icons.swift <carpeta de salida>\n".utf8))
    exit(2)
}
let out = URL(fileURLWithPath: args[1], isDirectory: true)
try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
try render(size: 192, kind: .rounded, to: out.appendingPathComponent("icon-192.png"))
try render(size: 512, kind: .rounded, to: out.appendingPathComponent("icon-512.png"))
try render(size: 512, kind: .bleed, to: out.appendingPathComponent("icon-maskable-512.png"))
try render(size: 180, kind: .bleed, to: out.appendingPathComponent("apple-touch-icon.png"))
print("iconos escritos en \(out.path)")
