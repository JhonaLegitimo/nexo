import Foundation

/// Acceso al núcleo Rust y guardado automático (0,5 s después del último cambio).
final class CoreBridge {
    private(set) var core: NexoCore
    /// Avisos de guardado que la interfaz debe mostrar (conflictos, errores).
    var onSaveIssues: (([SaveReport]) -> Void)?
    private var saveTimer: Timer?

    init(dataDir: String) throws {
        core = try NexoCore(dataDir: dataDir)
    }

    var dataDir: String { core.dataDir() }

    /// Cambia de carpeta de notas. Guarda antes lo pendiente.
    func switchFolder(to path: String) throws {
        let next = try NexoCore(dataDir: path)
        flushNow()
        core = next
    }

    func scheduleSave() {
        if let saveTimer, saveTimer.isValid {
            saveTimer.fireDate = Date(timeIntervalSinceNow: 0.5)
            return
        }
        saveTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: false) { [weak self] _ in
            self?.flushNow()
        }
    }

    @discardableResult
    func flushNow() -> [SaveReport] {
        saveTimer?.invalidate()
        saveTimer = nil
        let reports = core.flush()
        let issues = reports.filter { $0.conflictCopy != nil || $0.error != nil }
        if !issues.isEmpty {
            onSaveIssues?(issues)
        }
        return reports
    }

    func fileURL(of board: String) -> URL {
        URL(fileURLWithPath: dataDir).appendingPathComponent(board + ".canvas")
    }
}

extension Error {
    /// Mensaje en español para mostrar al usuario.
    var nexoMessage: String {
        if let e = self as? NexoError {
            switch e {
            case let .Io(msg): return "Error de archivo: \(msg)"
            case let .Parse(board, msg): return "No se pudo leer «\(board)»: \(msg)"
            case let .NotFound(what): return "No existe: \(what)"
            }
        }
        return localizedDescription
    }
}
