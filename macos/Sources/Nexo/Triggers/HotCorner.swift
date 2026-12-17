import AppKit

/// Esquina activa propia: escucha el movimiento del ratón (no pide permisos)
/// y abre Nexo si el puntero se queda 150 ms en la esquina elegida.
final class HotCorner {
    var position: HotCornerPosition {
        didSet { restart() }
    }

    private let action: () -> Void
    private var globalMonitor: Any?
    private var localMonitor: Any?
    private var screenObserver: NSObjectProtocol?
    private var screenFrames: [NSRect] = []
    private var dwell: Timer?
    /// Hay que salir de la esquina antes de que vuelva a dispararse.
    private var armed = true
    private static let reach: CGFloat = 3

    init(position: HotCornerPosition, action: @escaping () -> Void) {
        self.position = position
        self.action = action
        restart()
    }

    private func restart() {
        stop()
        guard position != .none else { return }
        // La geometría solo cambia al reconfigurar las pantallas.
        screenFrames = NSScreen.screens.map(\.frame)
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
        ) { [weak self] _ in
            self?.screenFrames = NSScreen.screens.map(\.frame)
        }
        globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.mouseMoved, .leftMouseDragged]) { [weak self] _ in
            self?.check()
        }
        localMonitor = NSEvent.addLocalMonitorForEvents(matching: [.mouseMoved]) { [weak self] event in
            self?.check()
            return event
        }
    }

    private func stop() {
        if let globalMonitor { NSEvent.removeMonitor(globalMonitor) }
        if let localMonitor { NSEvent.removeMonitor(localMonitor) }
        if let screenObserver { NotificationCenter.default.removeObserver(screenObserver) }
        screenObserver = nil
        globalMonitor = nil
        localMonitor = nil
        dwell?.invalidate()
        dwell = nil
    }

    private func check() {
        guard isInCorner(NSEvent.mouseLocation) else {
            dwell?.invalidate()
            dwell = nil
            armed = true
            return
        }
        guard armed, dwell == nil else { return }
        dwell = Timer.scheduledTimer(withTimeInterval: 0.15, repeats: false) { [weak self] _ in
            guard let self else { return }
            self.dwell = nil
            if self.armed, self.isInCorner(NSEvent.mouseLocation) {
                self.armed = false
                self.action()
            }
        }
    }

    private func isInCorner(_ p: NSPoint) -> Bool {
        guard let f = screenFrames.first(where: { $0.insetBy(dx: -1, dy: -1).contains(p) }) else {
            return false
        }
        let r = HotCorner.reach
        let left = p.x <= f.minX + r
        let right = p.x >= f.maxX - r - 1
        let bottom = p.y <= f.minY + r
        let top = p.y >= f.maxY - r - 1
        switch position {
        case .none: return false
        case .topLeft: return top && left
        case .topRight: return top && right
        case .bottomLeft: return bottom && left
        case .bottomRight: return bottom && right
        }
    }

    deinit {
        stop()
    }
}
