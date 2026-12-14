import AppKit

/// Panel que aparece sobre cualquier escritorio o app a pantalla completa sin
/// activar Nexo, así macOS no cambia de escritorio.
final class FloatingPanel: NSPanel {
    /// Atajos con ⌘. Devuelve `true` si se atendieron.
    var onKeyEquivalent: ((NSEvent) -> Bool)?
    /// El botón de cerrar solo oculta.
    var onClose: (() -> Void)?
    /// Pellizco y doble toque con dos dedos: van al lienzo, esté donde esté el puntero.
    var onZoomGesture: ((NSEvent) -> Void)?
    /// Empiezas a usar el panel: un clic, o dos dedos apoyados en el trackpad
    /// (puede empezar un pellizco).
    var onInteraction: (() -> Void)?

    init(contentRect: NSRect) {
        super.init(contentRect: contentRect,
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isFloatingPanel = true
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = false
        worksWhenModal = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        titleVisibility = .hidden
        titlebarAppearsTransparent = true
        // Una barra de herramientas vacía, como las de macOS 26: los botones de la
        // ventana bajan y quedan a la altura de la barra de Nexo (TopBar, que tiene
        // los suyos y recibe los clics) y, con la barra lateral flotante, dentro de ella.
        let toolbar = NSToolbar(identifier: "nexo.panel")
        toolbar.allowsUserCustomization = false
        self.toolbar = toolbar
        toolbarStyle = .unified
        titlebarSeparatorStyle = .none
        isMovableByWindowBackground = false
        isReleasedWhenClosed = false
        animationBehavior = .utilityWindow
        tabbingMode = .disallowed
        minSize = NSSize(width: 520, height: 360)
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if onKeyEquivalent?(event) == true {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    override func performClose(_ sender: Any?) {
        onClose?()
    }

    override func sendEvent(_ event: NSEvent) {
        switch event.type {
        case .magnify, .smartMagnify:
            if let onZoomGesture {
                onZoomGesture(event)
                return
            }
        case .leftMouseDown, .rightMouseDown, .otherMouseDown:
            onInteraction?()
        case .scrollWheel:
            // Al apoyar dos dedos llega un desplazamiento «puede empezar», antes
            // de saber si será desplazamiento o pellizco.
            if event.phase.contains(.mayBegin) {
                onInteraction?()
            }
        default:
            break
        }
        super.sendEvent(event)
    }
}
