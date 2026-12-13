import AppKit

/// Elemento de menú que ejecuta un cierre.
final class ActionItem: NSMenuItem {
    private var handler: (() -> Void)?

    convenience init(_ title: String, key: String = "", modifiers: NSEvent.ModifierFlags = [.command],
                     image: NSImage? = nil, enabled: Bool = true, _ handler: @escaping () -> Void) {
        self.init(title: title, action: enabled ? #selector(fire) : nil, keyEquivalent: key)
        keyEquivalentModifierMask = modifiers
        self.image = image
        self.handler = handler
        target = self
    }

    @objc private func fire() {
        handler?()
    }
}

func symbol(_ name: String, _ description: String, size: CGFloat = 14, weight: NSFont.Weight = .regular) -> NSImage? {
    NSImage(systemSymbolName: name, accessibilityDescription: description)?
        .withSymbolConfiguration(.init(pointSize: size, weight: weight))
}

/// Circulito de color para los menús.
func colorSwatch(_ color: NSColor?, size: CGFloat = 12) -> NSImage {
    NSImage(size: NSSize(width: size, height: size), flipped: false) { rect in
        let path = NSBezierPath(ovalIn: rect.insetBy(dx: 1, dy: 1))
        if let color {
            color.setFill()
            path.fill()
        } else {
            NSColor.secondaryLabelColor.setStroke()
            path.lineWidth = 1
            path.stroke()
        }
        return true
    }
}

func newGroup() -> String {
    UUID().uuidString
}

extension NSApplication {
    /// Si Nexo es la app que está delante. `isActive` no sirve para esto: con el
    /// panel como ventana con foco dice que sí aunque delante esté otra app.
    var isFrontmost: Bool {
        NSWorkspace.shared.frontmostApplication?.processIdentifier == ProcessInfo.processInfo.processIdentifier
    }
}

extension NSView {
    var isDarkMode: Bool {
        effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }
}

extension CGRect {
    init(corner a: CGPoint, _ b: CGPoint) {
        self.init(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(a.x - b.x), height: abs(a.y - b.y))
    }

    var center: CGPoint { CGPoint(x: midX, y: midY) }
}

/// Fecha corta y relativa para la lista de tableros.
enum ShortDate {
    private static let time: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "es_ES")
        f.dateFormat = "HH:mm"
        return f
    }()

    private static let day: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "es_ES")
        f.setLocalizedDateFormatFromTemplate("d MMM yyyy")
        return f
    }()

    static func string(ms: Int64) -> String {
        guard ms > 0 else { return "" }
        let date = Date(timeIntervalSince1970: TimeInterval(ms) / 1000)
        let cal = Calendar.current
        if cal.isDateInToday(date) { return "Hoy, " + time.string(from: date) }
        if cal.isDateInYesterday(date) { return "Ayer, " + time.string(from: date) }
        return day.string(from: date)
    }
}
