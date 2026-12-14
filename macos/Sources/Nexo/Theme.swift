import AppKit

/// Aspecto de Nexo: la mesa de trabajo en su gris de siempre con un toque de
/// verde, la barra lateral de cristal verde y controles de cristal (Liquid Glass)
/// desde macOS 26. En macOS anteriores los botones conservan su estilo de siempre.
enum Theme {
    /// El verde de Nexo. Es fijo: no cambia con el color de acento del sistema.
    static let green = NSColor(srgbRed: 0.204, green: 0.741, blue: 0.475, alpha: 1)

    /// Radio de la barra lateral flotante.
    static let panelRadius: CGFloat = 18

    /// Mesa de trabajo: el gris de siempre…
    static func canvas(_ dark: Bool) -> NSColor {
        dark ? NSColor(srgbRed: 0.106, green: 0.106, blue: 0.114, alpha: 1)
            : NSColor(srgbRed: 0.965, green: 0.965, blue: 0.957, alpha: 1)
    }

    /// …con un toque de verde arriba.
    static func canvasTop(_ dark: Bool) -> NSColor {
        canvas(dark).blended(withFraction: dark ? 0.05 : 0.06, of: green) ?? canvas(dark)
    }

    /// Barra lateral: lo que se ve a través de su cristal. Abajo, casi neutro…
    static func sidebarBase(_ dark: Bool) -> NSColor {
        dark ? NSColor(srgbRed: 0.090, green: 0.098, blue: 0.094, alpha: 1)
            : NSColor(srgbRed: 0.968, green: 0.974, blue: 0.968, alpha: 1)
    }

    /// …arriba, teñido de verde…
    static func sidebarTop(_ dark: Bool) -> NSColor {
        sidebarBase(dark).blended(withFraction: dark ? 0.11 : 0.12, of: green) ?? sidebarBase(dark)
    }

    /// …y un resplandor que entra por la esquina de arriba a la izquierda.
    static func sidebarGlow(_ dark: Bool) -> NSColor {
        green.withAlphaComponent(dark ? 0.11 : 0.12)
    }
}

/// Vista con el origen arriba a la izquierda, como el resto de Nexo.
class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// Fondo de la ventana: la mesa de trabajo y, solo detrás del cristal de la
/// barra lateral, el degradado verde (el cristal lo recoge; teñir el cristal no
/// da ese verde y se apaga cuando la ventana no está delante). Solo se vuelve a
/// pintar al cambiar de tamaño o de apariencia y al mostrar u ocultar la barra;
/// el lienzo, transparente, se compone encima.
final class BackdropView: NSView {
    /// El cristal de la barra lateral, en coordenadas de esta vista. Sin él
    /// (barra oculta, o macOS anterior a 26) no hay verde.
    var sidebarRect: NSRect? {
        didSet { if sidebarRect != oldValue { needsDisplay = true } }
    }

    override var isFlipped: Bool { true }
    override var isOpaque: Bool { true }
    // Arrastrar desde un hueco del fondo en la zona del título mueve la ventana.
    override var mouseDownCanMoveWindow: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        let b = bounds
        let dark = isDarkMode
        // El color de arriba se apaga hacia abajo (90° en una vista volteada va hacia abajo).
        let fade = NSRect(x: 0, y: 0, width: b.width, height: b.height * 0.8)
        Theme.canvas(dark).setFill()
        b.intersection(dirtyRect).fill()
        NSGradient(colors: [Theme.canvasTop(dark), Theme.canvas(dark)])?.draw(in: fade, angle: 90)

        guard let sidebar = sidebarRect, !sidebar.isEmpty else { return }
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect: sidebar, xRadius: Theme.panelRadius, yRadius: Theme.panelRadius).addClip()
        Theme.sidebarBase(dark).setFill()
        sidebar.fill()
        NSGradient(colors: [Theme.sidebarTop(dark), Theme.sidebarBase(dark)])?.draw(in: fade, angle: 90)
        // Un resplandor amplio desde la esquina de arriba a la izquierda de la ventana.
        let glow = Theme.sidebarGlow(dark)
        let center = NSPoint(x: b.width * 0.08, y: -b.height * 0.12)
        let radius = max(b.width, b.height) * 0.85
        NSGradient(colors: [glow, glow.withAlphaComponent(0)])?
            .draw(fromCenter: center, radius: 0, toCenter: center, radius: radius, options: [])
        NSGraphicsContext.restoreGraphicsState()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}

extension NSButton {
    /// Botón de cristal como los de macOS 26: redondo si solo lleva icono y en
    /// cápsula si lleva texto. Con `tint` el cristal se tiñe de ese color (el
    /// botón principal; macOS elige el color del icono para que se lea). En
    /// macOS anteriores no cambia: queda el estilo que ya tenía.
    func applyGlassStyle(tint: NSColor? = nil) {
        guard #available(macOS 26.0, *) else { return }
        bezelStyle = .glass
        borderShape = imagePosition == .imageOnly ? .circle : .capsule
        isBordered = true
        showsBorderOnlyWhileMouseInside = false
        bezelColor = tint
    }
}
