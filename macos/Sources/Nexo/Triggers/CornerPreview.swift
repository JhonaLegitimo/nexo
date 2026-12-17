import AppKit
import QuartzCore

/// Miniatura sin contenido del tablero. No toma el foco ni intercepta clics.
final class CornerPreview: NSPanel {
    private let position: HotCornerPosition
    private let progress = CAShapeLayer()

    init(position: HotCornerPosition, in area: CGRect) {
        self.position = position
        let size = CGSize(width: 138, height: 88)
        let origin = CGPoint(x: position.isLeft ? area.minX + 9 : area.maxX - size.width - 9,
                             y: position.isTop ? area.maxY - size.height - 9 : area.minY + 9)
        super.init(contentRect: CGRect(origin: origin, size: size), styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        ignoresMouseEvents = true
        hidesOnDeactivate = false
        canHide = false
        level = .popUpMenu
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        animationBehavior = .none
        let view = PreviewBoard(frame: CGRect(origin: .zero, size: size))
        view.wantsLayer = true
        contentView = view

        let track = CGMutablePath()
        track.move(to: CGPoint(x: 13, y: 10))
        track.addLine(to: CGPoint(x: size.width - 13, y: 10))
        progress.path = track
        progress.strokeColor = Theme.green.cgColor
        progress.lineWidth = 3
        progress.lineCap = .round
        view.layer?.addSublayer(progress)
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    func present(remaining: TimeInterval) {
        // La app puede haberse ocultado al devolver el foco a otra ventana.
        if NSApp.isHidden { NSApp.unhideWithoutActivation() }
        orderFrontRegardless()
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            progress.isHidden = true
            return
        }
        let slide = CABasicAnimation(keyPath: "transform")
        slide.fromValue = CATransform3DMakeTranslation(position.isLeft ? -20 : 20, position.isTop ? 14 : -14, 0)
        slide.toValue = CATransform3DIdentity
        slide.duration = 0.18
        slide.timingFunction = CAMediaTimingFunction(name: .easeOut)
        contentView?.layer?.add(slide, forKey: "slide")

        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.toValue = 1
        fade.duration = 0.16
        contentView?.layer?.add(fade, forKey: "fade")

        let fill = CABasicAnimation(keyPath: "strokeEnd")
        fill.fromValue = 0
        fill.toValue = 1
        fill.duration = remaining
        fill.timingFunction = CAMediaTimingFunction(name: .linear)
        progress.add(fill, forKey: "hold")
    }
}

/// El mismo motivo de tarjetas conectadas que el icono de Nexo.
private final class PreviewBoard: NSView {
    override func draw(_ dirtyRect: NSRect) {
        let body = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 14, yRadius: 14)
        Theme.canvas(isDarkMode).setFill()
        body.fill()
        NSColor.separatorColor.setStroke()
        body.stroke()

        let title = NSAttributedString(string: "Nexo", attributes: [
            .font: NSFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: NSColor.labelColor,
        ])
        title.draw(at: CGPoint(x: 13, y: 64))
        let links = NSBezierPath()
        for y: CGFloat in [29, 52] {
            links.move(to: CGPoint(x: 51, y: 40))
            links.curve(to: CGPoint(x: 83, y: y), controlPoint1: CGPoint(x: 68, y: 40),
                        controlPoint2: CGPoint(x: 66, y: y))
        }
        links.lineWidth = 1.6
        NSColor.secondaryLabelColor.setStroke()
        links.stroke()
        for (x, y, color) in [(13.0, 31.0, Theme.green), (83.0, 43.0, NSColor.systemOrange),
                              (83.0, 20.0, NSColor.systemPurple)] {
            let card = NSBezierPath(roundedRect: CGRect(x: x, y: y, width: 40, height: 18), xRadius: 5, yRadius: 5)
            CardPalette.fill(color, dark: isDarkMode).setFill()
            card.fill()
            color.withAlphaComponent(0.7).setStroke()
            card.stroke()
            color.setFill()
            NSBezierPath(roundedRect: CGRect(x: x + 5, y: y + 10, width: 14, height: 3), xRadius: 1.5, yRadius: 1.5).fill()
            NSColor.tertiaryLabelColor.setFill()
            NSBezierPath(roundedRect: CGRect(x: x + 5, y: y + 5, width: 27, height: 2), xRadius: 1, yRadius: 1).fill()
        }
        NSColor.quaternaryLabelColor.setFill()
        NSBezierPath(roundedRect: CGRect(x: 11.5, y: 8.5, width: 115, height: 3), xRadius: 1.5, yRadius: 1.5).fill()
    }
}
