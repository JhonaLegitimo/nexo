import AppKit
import QuartzCore

extension HotCornerPosition {
    var isLeft: Bool { self == .topLeft || self == .bottomLeft }
    var isTop: Bool { self == .topLeft || self == .topRight }

    func contains(_ point: CGPoint, in frame: CGRect) -> Bool {
        guard self != .none else { return false }
        // Los últimos cuatro puntos de cada eje, también en pantallas con origen negativo.
        let x = isLeft ? point.x - frame.minX : frame.maxX - point.x
        let y = isTop ? frame.maxY - point.y : point.y - frame.minY
        return (0...4).contains(x) && (0...4).contains(y)
    }
}

/// Un gesto por entrada. La intención se fija al entrar para que abrir Nexo
/// con el teclado durante la espera no provoque un cierre involuntario.
struct CornerGesture {
    static let openDelay: TimeInterval = 1.5
    static let closeDelay: TimeInterval = 0.15
    static let previewDelay: TimeInterval = 0.20

    enum Effect: Equatable {
        case none, preview(remaining: TimeInterval), cancel, open, close
    }

    private struct Hold {
        let screen: Int
        let started: TimeInterval
        let closing: Bool
        var previewing = false
    }
    private var hold: Hold?
    private var latched = false

    var isHolding: Bool { hold != nil }

    mutating func update(screen: Int?, visible: Bool, now: TimeInterval) -> Effect {
        guard let screen else {
            let cancel = hold?.previewing == true
            self = CornerGesture()
            return cancel ? .cancel : .none
        }
        guard !latched else { return .none }
        guard let current = hold, current.screen == screen else {
            let cancel = hold?.previewing == true
            hold = Hold(screen: screen, started: now, closing: visible)
            return cancel ? .cancel : .none
        }
        let elapsed = now - current.started
        if visible != current.closing {
            hold = nil
            latched = true
            return .cancel
        }
        if elapsed >= (visible ? Self.closeDelay : Self.openDelay) {
            hold = nil
            latched = true
            return visible ? .close : .open
        }
        if !visible, !current.previewing, elapsed >= Self.previewDelay {
            hold?.previewing = true
            return .preview(remaining: Self.openDelay - elapsed)
        }
        return .none
    }
}

/// El primer movimiento despierta el detector. Mientras el ratón se mueve,
/// el temporizador limita la frecuencia de las consultas de posición.
final class HotCorner {
    /// Devuelve el cierre que retira los dos monitores, o nil si faltó alguno.
    typealias ObserveMovement = (@escaping () -> Void) -> (() -> Void)?

    var position: HotCornerPosition {
        didSet { if oldValue != position { reset() } }
    }
    private weak var panel: PanelController?
    private let location: () -> NSPoint
    private var screens: [NSScreen] = []
    private var frames: [CGRect] = []
    private var timer: Timer?
    private let observeMovement: ObserveMovement
    private var stopObserving: (() -> Void)?
    private var lastPoint: NSPoint?
    private var lastMove: TimeInterval = 0
    private var gesture = CornerGesture()
    private var preview: CornerPreview?
    private var sleeping = false
    private var inactive = false
    private var isEnabled: Bool { position != .none && !sleeping && !inactive }

    init(position: HotCornerPosition, panel: PanelController,
         observeMovement: @escaping ObserveMovement = HotCorner.monitorMouse,
         location: @escaping () -> NSPoint = { NSEvent.mouseLocation }) {
        self.position = position
        self.location = location
        self.panel = panel
        self.observeMovement = observeMovement
        NotificationCenter.default.addObserver(self, selector: #selector(screensChanged),
            name: NSApplication.didChangeScreenParametersNotification, object: nil)
        let center = NSWorkspace.shared.notificationCenter
        for name in [NSWorkspace.screensDidSleepNotification, NSWorkspace.screensDidWakeNotification,
                     NSWorkspace.sessionDidResignActiveNotification, NSWorkspace.sessionDidBecomeActiveNotification] {
            center.addObserver(self, selector: #selector(workspaceChanged(_:)), name: name, object: nil)
        }
        reset()
    }

    @objc private func screensChanged() { reset() }

    @objc private func workspaceChanged(_ notification: Notification) {
        switch notification.name {
        case NSWorkspace.screensDidSleepNotification: sleeping = true
        case NSWorkspace.screensDidWakeNotification: sleeping = false
        case NSWorkspace.sessionDidResignActiveNotification: inactive = true
        case NSWorkspace.sessionDidBecomeActiveNotification: inactive = false
        default: return
        }
        reset()
    }

    private func reset() {
        stopSampling()
        dismissPreview()
        gesture = CornerGesture()
        if position == .none {
            stopObserving?()
            stopObserving = nil
        }
        guard isEnabled else { return }
        screens = NSScreen.screens
        frames = screens.map(\.frame)
        // En macOS 27, retirar el monitor global deja una referencia a un puerto
        // Mach cerrado. Conserva ambos monitores entre pausas y cambios de pantalla.
        guard stopObserving == nil else { return }
        stopObserving = observeMovement { [weak self] in
            guard let self, self.timer == nil else { return }
            self.sample()
        }
        // Si AppKit no pudo instalar ambos avisos, sigue funcionando por muestreo.
        if stopObserving == nil { schedule() }
    }

    private static func monitorMouse(_ moved: @escaping () -> Void) -> (() -> Void)? {
        let events: NSEvent.EventTypeMask = [.mouseMoved, .leftMouseDragged]
        guard let local = NSEvent.addLocalMonitorForEvents(matching: events, handler: { event in
            moved()
            return event
        }) else { return nil }
        guard let global = NSEvent.addGlobalMonitorForEvents(matching: events, handler: { _ in moved() }) else {
            NSEvent.removeMonitor(local)
            return nil
        }
        return {
            NSEvent.removeMonitor(global)
            NSEvent.removeMonitor(local)
        }
    }

    private func stopSampling() {
        timer?.invalidate()
        timer = nil
        lastPoint = nil
    }

    private func schedule() {
        let interval: TimeInterval = gesture.isHolding ? 0.025 : (panel?.isPresented == true ? 0.05 : 0.16)
        guard timer?.timeInterval != interval else { return }
        timer?.invalidate()
        let next = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            self?.sample()
        }
        next.tolerance = interval * 0.12
        RunLoop.main.add(next, forMode: .common)
        timer = next
    }

    func sample(at now: TimeInterval = CACurrentMediaTime()) {
        guard isEnabled, let panel else { return }
        let point = location()
        if point != lastPoint {
            lastPoint = point
            lastMove = now
        }
        let screen = frames.firstIndex { position.contains(point, in: $0) }
        let effect = gesture.update(screen: screen, visible: panel.isPresented, now: now)
        switch effect {
        case .none: break
        case let .preview(remaining):
            if let screen {
                preview = CornerPreview(position: position, in: screens[screen].visibleFrame)
                preview?.present(remaining: remaining)
            }
        case .cancel: dismissPreview()
        case .open:
            dismissPreview()
            panel.show(on: screen.map { screens[$0] })
        case .close:
            panel.hide()
        }
        guard isEnabled else { return }
        if stopObserving != nil && !gesture.isHolding && now - lastMove >= 0.45 {
            stopSampling()
        } else {
            schedule()
        }
    }

    private func dismissPreview() {
        preview?.close()
        preview = nil
    }

    deinit {
        stopObserving?()
        timer?.invalidate()
        preview?.close()
        NotificationCenter.default.removeObserver(self)
        NSWorkspace.shared.notificationCenter.removeObserver(self)
    }
}
