import AppKit

/// Medidas, tipografía y colores de las tarjetas.
enum CardStyle {
    static let padX: CGFloat = 12
    static let padY: CGFloat = 10
    static let minHeight: CGFloat = 40
    static let defaultWidth: CGFloat = 260
    static let cornerRadius: CGFloat = 10
    static let bodyFont = NSFont.systemFont(ofSize: 14)
    static let boldFont = NSFont.systemFont(ofSize: 14, weight: .semibold)
    static let markerWidth: CGFloat = 18
    static let indentStep: CGFloat = 16
    static let checkboxSize: CGFloat = 13
    static let paragraphGap: CGFloat = 2

    static func headingFont(_ level: Int) -> NSFont {
        switch level {
        case 1: return .systemFont(ofSize: 20, weight: .bold)
        case 2: return .systemFont(ofSize: 17, weight: .bold)
        default: return .systemFont(ofSize: 15, weight: .semibold)
        }
    }

    static let paragraph = makeParagraph(editing: false)
    private static let editorParagraph = makeParagraph(editing: true)

    private static func makeParagraph(editing: Bool) -> NSParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 1
        p.lineBreakMode = .byWordWrapping
        // TextKit ya cuenta el interlineado antes del siguiente párrafo.
        if editing { p.paragraphSpacing = paragraphGap - p.lineSpacing }
        return p
    }

    /// Atributos del editor (texto en bruto, sin dibujar viñetas ni casillas).
    static var editorAttributes: [NSAttributedString.Key: Any] {
        [.font: bodyFont, .foregroundColor: NSColor.labelColor, .paragraphStyle: editorParagraph]
    }

    private static let measurer = NSLayoutManager()

    static func lineHeight(_ font: NSFont) -> CGFloat {
        ceil(measurer.defaultLineHeight(for: font))
    }

    /// Nivel de título si la línea empieza con `#`.
    static func headingLevel(_ line: String) -> Int? {
        let hashes = line.prefix { $0 == "#" }.count
        guard hashes > 0, hashes <= 6, line.dropFirst(hashes).hasPrefix(" ") else { return nil }
        return min(hashes, 3)
    }
}

/// Los 6 colores de JSON Canvas (los mismos que usa Obsidian) y su uso.
enum CardPalette {
    static let presets: [(id: String, name: String, color: NSColor)] = [
        ("1", "Rojo", NSColor(srgbRed: 0.984, green: 0.275, blue: 0.298, alpha: 1)),
        ("2", "Naranja", NSColor(srgbRed: 0.914, green: 0.592, blue: 0.247, alpha: 1)),
        ("3", "Amarillo", NSColor(srgbRed: 0.878, green: 0.871, blue: 0.443, alpha: 1)),
        ("4", "Verde", NSColor(srgbRed: 0.267, green: 0.812, blue: 0.431, alpha: 1)),
        ("5", "Cian", NSColor(srgbRed: 0.325, green: 0.875, blue: 0.867, alpha: 1)),
        ("6", "Morado", NSColor(srgbRed: 0.659, green: 0.510, blue: 1.0, alpha: 1)),
    ]

    static func color(_ id: String?) -> NSColor? {
        guard let id, !id.isEmpty else { return nil }
        if let preset = presets.first(where: { $0.id == id }) {
            return preset.color
        }
        var hex = id.hasPrefix("#") ? String(id.dropFirst()) : id
        if hex.count == 3 {
            hex = hex.map { "\($0)\($0)" }.joined()
        }
        guard hex.count == 6, let value = UInt32(hex, radix: 16) else { return nil }
        return NSColor(srgbRed: CGFloat((value >> 16) & 0xFF) / 255,
                       green: CGFloat((value >> 8) & 0xFF) / 255,
                       blue: CGFloat(value & 0xFF) / 255, alpha: 1)
    }

    static func fill(_ color: NSColor?, dark: Bool) -> NSColor {
        let base = dark ? NSColor(srgbRed: 0.165, green: 0.165, blue: 0.175, alpha: 1) : NSColor.white
        guard let color else { return base }
        return base.blended(withFraction: dark ? 0.24 : 0.17, of: color) ?? base
    }

    static func border(_ color: NSColor?, dark: Bool) -> NSColor {
        guard let color else {
            return dark ? NSColor(white: 1, alpha: 0.13) : NSColor(white: 0, alpha: 0.13)
        }
        return color.withAlphaComponent(dark ? 0.8 : 0.9)
    }
}

/// Colores del lienzo. El fondo lo pinta la ventana (`Theme.canvas`).
enum CanvasColors {
    /// Relleno de las etiquetas de las flechas y de los puntos para unir tarjetas.
    static func chip(_ dark: Bool) -> NSColor {
        CardPalette.fill(nil, dark: dark)
    }

    static func dot(_ dark: Bool) -> NSColor {
        dark ? NSColor(white: 1, alpha: 0.11) : NSColor(white: 0, alpha: 0.13)
    }

    static func arrow(_ dark: Bool) -> NSColor {
        dark ? NSColor(white: 1, alpha: 0.5) : NSColor(white: 0, alpha: 0.45)
    }
}

/// Texto de una tarjeta ya maquetado: títulos `#`, viñetas, casillas
/// `- [ ]` y **negrita**. Cada línea es un párrafo con su posición, así
/// se sabe dónde cae cada casilla para marcarla con un clic.
final class CardLayout {
    enum Kind {
        case text, heading, bullet, blank
        case check(Bool)
    }

    struct Para {
        let kind: Kind
        let text: NSAttributedString
        let markerX: CGFloat
        let textX: CGFloat
        let y: CGFloat
        let height: CGFloat
        let lineHeight: CGFloat
        let line: Int
        let sourceRange: NSRange
    }

    let text: String
    let cardWidth: CGFloat
    let kind: String
    let paras: [Para]
    let contentHeight: CGFloat

    var fitHeight: CGFloat {
        max(CardStyle.minHeight, ceil(contentHeight + 2 * CardStyle.padY))
    }

    init(text: String, cardWidth: CGFloat, kind: String) {
        self.text = text
        self.cardWidth = cardWidth
        self.kind = kind
        let contentWidth = max(20, cardWidth - 2 * CardStyle.padX)
        let source: String
        switch kind {
        case "file": source = "📄 " + ((text as NSString).lastPathComponent)
        case "link": source = "🔗 " + text
        default: source = text
        }
        var paras: [Para] = []
        var y: CGFloat = 0
        let lines = source.components(separatedBy: "\n")
        var offset = 0
        for (index, raw) in lines.enumerated() {
            let range = NSRange(location: offset, length: raw.utf16.count)
            offset = NSMaxRange(range) + 1
            let parsed = CardLayout.parse(raw)
            let indent = CGFloat(min(parsed.depth, 6)) * CardStyle.indentStep
            var font = CardStyle.bodyFont
            var markerX = indent
            var textX = indent
            var dimmed = false
            switch parsed.kind {
            case .heading:
                font = CardStyle.headingFont(parsed.level)
                markerX = 0
                textX = 0
            case .bullet:
                textX = indent + CardStyle.markerWidth - 4
            case .check(let done):
                textX = indent + CardStyle.markerWidth + 2
                dimmed = done
            case .text, .blank:
                break
            }
            let lineHeight = CardStyle.lineHeight(font)
            if case .blank = parsed.kind {
                let h = ceil(lineHeight * 0.6)
                paras.append(Para(kind: .blank, text: NSAttributedString(), markerX: 0, textX: 0, y: y,
                                  height: h, lineHeight: h, line: index, sourceRange: range))
                y += h + CardStyle.paragraphGap
                continue
            }
            let attributed = CardLayout.inline(parsed.content, font: font, dimmed: dimmed)
            let width = max(10, contentWidth - textX)
            let measured = attributed.boundingRect(with: NSSize(width: width, height: 100_000),
                                                   options: [.usesLineFragmentOrigin, .usesFontLeading])
            let height = max(lineHeight, ceil(measured.height))
            paras.append(Para(kind: parsed.kind, text: attributed, markerX: markerX, textX: textX, y: y,
                              height: height, lineHeight: lineHeight, line: index, sourceRange: range))
            y += height + CardStyle.paragraphGap
            if case .heading = parsed.kind {
                y += 3
            }
        }
        self.paras = paras
        contentHeight = max(0, y - CardStyle.paragraphGap)
    }

    // MARK: Lectura de cada línea

    private struct Parsed {
        var kind: Kind
        var depth: Int
        var level: Int
        var content: String
    }

    private static let checkOpen = ["- [ ] ", "* [ ] ", "+ [ ] "]
    private static let checkDone = ["- [x] ", "- [X] ", "* [x] ", "* [X] ", "+ [x] ", "+ [X] "]
    private static let bullets = ["- ", "* ", "+ ", "• ", "◦ ", "▪ ", "– "]

    private static func parse(_ raw: String) -> Parsed {
        var depth = 0
        var spaces = 0
        var start = raw.startIndex
        while start < raw.endIndex {
            let ch = raw[start]
            if ch == "\t" {
                depth += 1
                spaces = 0
            } else if ch == " " {
                spaces += 1
                if spaces == 2 {
                    depth += 1
                    spaces = 0
                }
            } else {
                break
            }
            start = raw.index(after: start)
        }
        let rest = String(raw[start...])
        if rest.trimmingCharacters(in: .whitespaces).isEmpty {
            return Parsed(kind: .blank, depth: 0, level: 0, content: "")
        }
        if let level = CardStyle.headingLevel(rest) {
            let hashes = rest.prefix { $0 == "#" }.count
            return Parsed(kind: .heading, depth: 0, level: level,
                          content: String(rest.dropFirst(hashes)).trimmingCharacters(in: .whitespaces))
        }
        for marker in checkOpen where rest.hasPrefix(marker) || rest == String(marker.dropLast()) {
            return Parsed(kind: .check(false), depth: depth, level: 0, content: String(rest.dropFirst(marker.count)))
        }
        for marker in checkDone where rest.hasPrefix(marker) || rest == String(marker.dropLast()) {
            return Parsed(kind: .check(true), depth: depth, level: 0, content: String(rest.dropFirst(marker.count)))
        }
        for marker in bullets where rest.hasPrefix(marker) {
            return Parsed(kind: .bullet, depth: depth, level: 0, content: String(rest.dropFirst(marker.count)))
        }
        return Parsed(kind: .text, depth: depth, level: 0, content: rest)
    }

    /// Aplica **negrita** dentro de la línea.
    private static func inline(_ text: String, font: NSFont, dimmed: Bool) -> NSAttributedString {
        var base: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: dimmed ? NSColor.secondaryLabelColor : NSColor.labelColor,
            .paragraphStyle: CardStyle.paragraph,
        ]
        if dimmed {
            base[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        }
        let bold = NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask)
        let out = NSMutableAttributedString()
        var rest = Substring(text)
        while let open = rest.range(of: "**") {
            let after = rest[open.upperBound...]
            guard let close = after.range(of: "**"), close.lowerBound > after.startIndex else { break }
            out.append(NSAttributedString(string: String(rest[..<open.lowerBound]), attributes: base))
            var strong = base
            strong[.font] = bold
            out.append(NSAttributedString(string: String(after[..<close.lowerBound]), attributes: strong))
            rest = after[close.upperBound...]
        }
        out.append(NSAttributedString(string: String(rest), attributes: base))
        return out
    }

    // MARK: Dibujo

    /// Dibuja el contenido con la esquina superior izquierda de la tarjeta en `origin`.
    func draw(at origin: CGPoint) {
        let left = origin.x + CardStyle.padX
        let top = origin.y + CardStyle.padY
        let contentWidth = max(20, cardWidth - 2 * CardStyle.padX)
        for para in paras {
            let y = top + para.y
            switch para.kind {
            case .bullet:
                let d: CGFloat = 5
                let dot = CGRect(x: left + para.markerX + 3, y: y + para.lineHeight / 2 - d / 2, width: d, height: d)
                NSColor.secondaryLabelColor.setFill()
                NSBezierPath(ovalIn: dot).fill()
            case .check(let done):
                drawCheckbox(checkboxRect(para, left: left, top: top), done: done)
            default:
                break
            }
            guard para.text.length > 0 else { continue }
            let rect = CGRect(x: left + para.textX, y: y, width: max(10, contentWidth - para.textX), height: para.height + 2)
            para.text.draw(with: rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
        }
    }

    private func checkboxRect(_ para: Para, left: CGFloat, top: CGFloat) -> CGRect {
        let s = CardStyle.checkboxSize
        return CGRect(x: left + para.markerX + 1, y: top + para.y + (para.lineHeight - s) / 2, width: s, height: s)
    }

    private func drawCheckbox(_ r: CGRect, done: Bool) {
        let box = NSBezierPath(roundedRect: r, xRadius: 3.5, yRadius: 3.5)
        if done {
            NSColor.controlAccentColor.setFill()
            box.fill()
            let mark = NSBezierPath()
            mark.move(to: CGPoint(x: r.minX + 3, y: r.midY + 0.2))
            mark.line(to: CGPoint(x: r.minX + 5.6, y: r.maxY - 3.2))
            mark.line(to: CGPoint(x: r.maxX - 2.8, y: r.minY + 3.4))
            mark.lineWidth = 1.7
            mark.lineCapStyle = .round
            mark.lineJoinStyle = .round
            NSColor.white.setStroke()
            mark.stroke()
        } else {
            NSColor.secondaryLabelColor.setStroke()
            box.lineWidth = 1.2
            box.stroke()
        }
    }

    /// Línea de la casilla bajo `point` (relativo a la esquina de la tarjeta).
    func checkboxLine(at point: CGPoint) -> Int? {
        for para in paras {
            guard case .check = para.kind else { continue }
            let r = checkboxRect(para, left: CardStyle.padX, top: CardStyle.padY).insetBy(dx: -5, dy: -4)
            if r.contains(point) {
                return para.line
            }
        }
        return nil
    }

    /// Marca o desmarca la casilla de la línea `line`.
    static func toggleCheckbox(in text: String, line: Int) -> String {
        var lines = text.components(separatedBy: "\n")
        guard line >= 0, line < lines.count else { return text }
        let raw = lines[line]
        if let r = raw.range(of: "[ ]") {
            lines[line] = raw.replacingCharacters(in: r, with: "[x]")
        } else if let r = raw.range(of: "[x]") ?? raw.range(of: "[X]") {
            lines[line] = raw.replacingCharacters(in: r, with: "[ ]")
        }
        return lines.joined(separator: "\n")
    }

    /// ¿Todas las líneas con texto (sin contar los títulos) son casillas?
    static func isChecklist(_ lines: [String]) -> Bool {
        let content = lines.filter { (line: String) -> Bool in
            let rest = String(line.drop { $0 == " " || $0 == "\t" })
            return !rest.trimmingCharacters(in: .whitespaces).isEmpty && CardStyle.headingLevel(rest) == nil
        }
        return !content.isEmpty && content.allSatisfy { (line: String) -> Bool in
            let rest = line.drop { $0 == " " || $0 == "\t" }
            return (checkOpen + checkDone).contains { rest.hasPrefix($0) }
        }
    }

    /// ⇧⌘L, como en Notas: pone una casilla al principio de cada línea (las viñetas
    /// y los números pasan a casilla) o, con `on` en falso, las quita. Los títulos
    /// no cambian y una línea vacía solo recibe casilla si es la única.
    static func setChecklist(_ lines: [String], on: Bool) -> [String] {
        lines.map { (line: String) -> String in
            let indent = String(line.prefix { $0 == " " || $0 == "\t" })
            let rest = String(line.dropFirst(indent.count))
            if CardStyle.headingLevel(rest) != nil {
                return line
            }
            let check = (checkOpen + checkDone).first { rest.hasPrefix($0) }
            if !on {
                guard let check else { return line }
                return indent + String(rest.dropFirst(check.count))
            }
            if check != nil {
                return line
            }
            if rest.trimmingCharacters(in: .whitespaces).isEmpty {
                return lines.count == 1 ? indent + "- [ ] " : line
            }
            if let bullet = bullets.first(where: { rest.hasPrefix($0) }) {
                return indent + "- [ ] " + String(rest.dropFirst(bullet.count))
            }
            if let number = numberedPrefixLength(rest) {
                return indent + "- [ ] " + String(rest.dropFirst(number))
            }
            return indent + "- [ ] " + rest
        }
    }

    /// Largo de «1. » o «1) » al principio de `s`.
    private static func numberedPrefixLength(_ s: String) -> Int? {
        let digits = s.prefix { $0.isASCII && $0.isNumber }.count
        guard (1...3).contains(digits) else { return nil }
        let after = s.dropFirst(digits)
        return after.hasPrefix(". ") || after.hasPrefix(") ") ? digits + 2 : nil
    }

    /// ¿Sin texto, o solo con viñetas o casillas vacías?
    static func isBlank(_ text: String) -> Bool {
        let markers = Set((checkOpen + checkDone + bullets).map { $0.trimmingCharacters(in: .whitespaces) })
        return text.components(separatedBy: "\n").allSatisfy { (line: String) -> Bool in
            let rest = line.trimmingCharacters(in: .whitespacesAndNewlines)
            return rest.isEmpty || markers.contains(rest)
        }
    }
}
