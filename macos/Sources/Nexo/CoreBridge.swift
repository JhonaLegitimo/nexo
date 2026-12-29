import Foundation

/// Acceso al núcleo Rust y guardado automático (0,5 s después del último cambio).
final class CoreBridge {
    private(set) var core: NexoCore
    /// Avisos de guardado que la interfaz debe mostrar (conflictos, errores).
    var onSaveIssues: (([SaveReport]) -> Void)?
    private var saveTimer: Timer?
    // El lienzo aplica pasos de arrastre en memoria. Solo el último llega al disco y a la nube.
    var dragging = false {
        didSet {
            guard dragging != oldValue else { return }
            if dragging {
                saveTimer?.invalidate()
                saveTimer = nil
            } else if core.hasUnsaved() {
                scheduleSave()
            }
        }
    }
    private let saves = DispatchQueue(label: "local.nexo.saves", qos: .utility)
    private let searches = DispatchQueue(label: "local.nexo.search", qos: .userInitiated)
    private var pendingSearch: DispatchWorkItem?
    private var searchID: UInt64 = 0

    init(dataDir: String) throws {
        core = try NexoCore(dataDir: dataDir)
    }

    var dataDir: String { core.dataDir() }

    /// Cambia de carpeta de notas. Guarda antes lo pendiente.
    func switchFolder(to path: String) throws {
        let next = try NexoCore(dataDir: path)
        let reports = flushNow()
        if let error = reports.compactMap(\.error).first {
            throw NexoError.Io(msg: error)
        }
        cancelSearch()
        core = next
    }

    func scheduleSave() {
        guard !dragging else { return }
        if let saveTimer, saveTimer.isValid {
            saveTimer.fireDate = Date(timeIntervalSinceNow: 0.5)
            return
        }
        saveTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: false) { [weak self] _ in
            self?.saveInBackground()
        }
    }

    func saveInBackground() {
        saveTimer?.invalidate()
        saveTimer = nil
        guard core.hasUnsaved() else { return }
        saves.async { [weak self, core] in
            guard !core.savePending() else { return }
            // Resuelve los conflictos en el hilo de la interfaz para incluir
            // lo escrito mientras se guardaba la copia en segundo plano.
            DispatchQueue.main.async { [weak self] in
                guard let self, self.core === core else { return }
                self.flushNow()
            }
        }
    }

    /// Al salir o cambiar la carpeta debe terminar también la última escritura.
    @discardableResult
    func flushNow() -> [SaveReport] {
        saveTimer?.invalidate()
        saveTimer = nil
        let reports = saves.sync { core.flush() }
        let issues = reports.filter { $0.conflictCopy != nil || $0.error != nil }
        if !issues.isEmpty {
            onSaveIssues?(issues)
        }
        return reports
    }

    func cancelSearch() {
        searchID &+= 1
        pendingSearch?.cancel()
        pendingSearch = nil
        core.cancelSearch()
    }

    /// El número de consulta protege también frente a un resultado ya enviado
    /// al hilo principal cuando se borró el campo o se cambió de carpeta.
    func search(_ query: String, immediately: Bool = false, completion: @escaping ([SearchHit]) -> Void) {
        cancelSearch()
        let id = searchID
        let task = DispatchWorkItem { [weak self, core] in
            let hits = core.search(query: query, limit: 80)
            DispatchQueue.main.async { [weak self] in
                guard let self, self.searchID == id else { return }
                self.pendingSearch = nil
                completion(hits)
            }
        }
        pendingSearch = task
        searches.asyncAfter(deadline: .now() + (immediately ? 0 : 0.1), execute: task)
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
