import AppKit

// DIAGNÓSTICO-PELLIZCO: registro temporal de los gestos del trackpad, para ver por
// dónde llega (o no) el pellizco. Se quita cuando quede resuelto.
// Escribe en ~/Library/Logs/Nexo/gestos.log: solo tipos de evento, fases y estado
// de las ventanas, nunca el texto de las notas.
enum GestureLog {
    private static let url: URL = {
        let dir = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/Nexo", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("gestos.log")
    }()

    private static let handle: FileHandle? = {
        let fm = FileManager.default
        if let size = (try? fm.attributesOfItem(atPath: url.path))?[.size] as? Int, size > 2_000_000 {
            try? fm.removeItem(at: url)
        }
        if !fm.fileExists(atPath: url.path) {
            fm.createFile(atPath: url.path, contents: nil)
        }
        let handle = try? FileHandle(forWritingTo: url)
        _ = try? handle?.seekToEnd()
        return handle
    }()

    private static let clock: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm:ss.SSS"
        return f
    }()

    static func write(_ line: String) {
        let text = "\(clock.string(from: Date()))  \(line)\n"
        try? handle?.write(contentsOf: Data(text.utf8))
    }

    /// Tipo, fase y, en el pellizco, cuánto cambia. Solo lee las propiedades que
    /// cada tipo admite: pedir `phase` o `magnification` a otro tipo lanza una excepción.
    static func describe(_ event: NSEvent) -> String {
        switch event.type {
        case .magnify:
            return "pellizco \(phase(event.phase)) \(String(format: "%+.3f", event.magnification))"
        case .smartMagnify:
            return "doble toque"
        case .rotate:
            return "rotación \(phase(event.phase))"
        case .swipe:
            return "deslizar"
        case .gesture:
            return "gesto"
        case .beginGesture:
            return "inicio de gesto"
        case .endGesture:
            return "fin de gesto"
        case .scrollWheel:
            var text = "desplazamiento \(phase(event.phase))"
            if !event.momentumPhase.isEmpty {
                text += " inercia \(phase(event.momentumPhase))"
            }
            return text
        default:
            return "tipo \(event.type.rawValue)"
        }
    }

    /// Los desplazamientos solo se anotan al tocar, empezar y soltar, no cada paso.
    static func isWorthLogging(_ event: NSEvent) -> Bool {
        guard event.type == .scrollWheel else { return true }
        guard event.momentumPhase.isEmpty else { return false }
        return !event.phase.isEmpty && !event.phase.contains(.changed)
    }

    private static func phase(_ p: NSEvent.Phase) -> String {
        if p.isEmpty { return "sin-fase" }
        var parts: [String] = []
        if p.contains(.mayBegin) { parts.append("puede-empezar") }
        if p.contains(.began) { parts.append("empieza") }
        if p.contains(.changed) { parts.append("cambia") }
        if p.contains(.stationary) { parts.append("quieto") }
        if p.contains(.ended) { parts.append("termina") }
        if p.contains(.cancelled) { parts.append("cancelado") }
        return parts.joined(separator: "+")
    }
}
