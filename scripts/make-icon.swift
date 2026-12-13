// Dibuja el icono de Nexo (tarjetas unidas por flechas) en un .iconset.
// Uso: swiftc make-icon.swift -o make-icon && ./make-icon AppIcon.iconset
import AppKit

let output = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "AppIcon.iconset"
try FileManager.default.createDirectory(atPath: output, withIntermediateDirectories: true)

func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: r, green: g, blue: b, alpha: a)
}

/// Dibuja en un lienzo de 1024 × 1024 con el origen abajo a la izquierda.
func drawIcon(_ ctx: CGContext) {
    let body = CGRect(x: 100, y: 100, width: 824, height: 824)
    let shape = CGPath(roundedRect: body, cornerWidth: 185, cornerHeight: 185, transform: nil)

    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: rgb(0, 0, 0, 0.35))
    ctx.addPath(shape)
    ctx.setFillColor(rgb(0.2, 0.18, 0.5))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(shape)
    ctx.clip()
    let gradient = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB),
                              colors: [rgb(0.47, 0.40, 1.0), rgb(0.22, 0.17, 0.62)] as CFArray,
                              locations: [0, 1])!
    ctx.drawLinearGradient(gradient, start: CGPoint(x: 300, y: 924), end: CGPoint(x: 724, y: 100),
                           options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])

    // Flechas: de la idea principal a dos ideas conectadas.
    let parent = CGRect(x: 170, y: 447, width: 300, height: 130)
    let top = CGRect(x: 600, y: 640, width: 260, height: 112)
    let bottom = CGRect(x: 600, y: 272, width: 260, height: 112)
    ctx.setStrokeColor(rgb(1, 1, 1, 0.92))
    ctx.setFillColor(rgb(1, 1, 1, 0.92))
    ctx.setLineWidth(20)
    ctx.setLineCap(.round)
    for target in [top, bottom] {
        let start = CGPoint(x: parent.maxX, y: parent.midY)
        let end = CGPoint(x: target.minX - 30, y: target.midY)
        ctx.move(to: start)
        ctx.addCurve(to: end, control1: CGPoint(x: start.x + 80, y: start.y),
                     control2: CGPoint(x: end.x - 80, y: end.y))
        ctx.strokePath()
        ctx.move(to: CGPoint(x: target.minX - 4, y: target.midY))
        ctx.addLine(to: CGPoint(x: target.minX - 50, y: target.midY + 28))
        ctx.addLine(to: CGPoint(x: target.minX - 50, y: target.midY - 28))
        ctx.closePath()
        ctx.fillPath()
    }

    // Tarjetas blancas con una franja de color y una línea de «texto».
    let cards: [(CGRect, CGColor)] = [
        (parent, rgb(0.66, 0.51, 1.0)),
        (top, rgb(0.91, 0.59, 0.25)),
        (bottom, rgb(0.27, 0.81, 0.43)),
    ]
    for (rect, accent) in cards {
        ctx.setShadow(offset: CGSize(width: 0, height: -6), blur: 14, color: rgb(0.05, 0.02, 0.2, 0.35))
        ctx.addPath(CGPath(roundedRect: rect, cornerWidth: 30, cornerHeight: 30, transform: nil))
        ctx.setFillColor(rgb(1, 1, 1))
        ctx.fillPath()
        ctx.setShadow(offset: .zero, blur: 0, color: nil)
        let bar = CGRect(x: rect.minX + 30, y: rect.maxY - 50, width: rect.width * 0.45, height: 22)
        ctx.addPath(CGPath(roundedRect: bar, cornerWidth: 11, cornerHeight: 11, transform: nil))
        ctx.setFillColor(accent)
        ctx.fillPath()
        let line = CGRect(x: rect.minX + 30, y: rect.maxY - 88, width: rect.width - 60, height: 16)
        ctx.addPath(CGPath(roundedRect: line, cornerWidth: 8, cornerHeight: 8, transform: nil))
        ctx.setFillColor(rgb(0.82, 0.82, 0.86))
        ctx.fillPath()
    }
    ctx.restoreGState()
}

func render(_ pixels: Int) throws -> Data {
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                                     bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                     colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
          let context = NSGraphicsContext(bitmapImageRep: rep) else {
        throw NSError(domain: "make-icon", code: 1)
    }
    rep.size = NSSize(width: pixels, height: pixels)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    let ctx = context.cgContext
    let s = CGFloat(pixels) / 1024
    ctx.scaleBy(x: s, y: s)
    drawIcon(ctx)
    context.flushGraphics()
    NSGraphicsContext.restoreGraphicsState()
    guard let png = rep.representation(using: .png, properties: [:]) else {
        throw NSError(domain: "make-icon", code: 2)
    }
    return png
}

let sizes: [(String, Int)] = [
    ("16x16", 16), ("16x16@2x", 32), ("32x32", 32), ("32x32@2x", 64),
    ("128x128", 128), ("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512),
    ("512x512", 512), ("512x512@2x", 1024),
]
for (name, pixels) in sizes {
    try render(pixels).write(to: URL(fileURLWithPath: "\(output)/icon_\(name).png"))
}
print("Icono generado en \(output)")
