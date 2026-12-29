import AppKit

/// Muestra, oculta y libera el panel; abre tableros y reparte los atajos.
final class PanelController: NSObject, NSWindowDelegate {
    let bridge: CoreBridge
    private(set) var panel: FloatingPanel?
    private var root: RootView?
    private var releaseTimer: Timer?
    private(set) var currentBoard: String?
    var openSettings: (() -> Void)?

    // Un segundo de margen para alternar rápidamente sin reconstruir la ventana.
    private static let releaseDelay: TimeInterval = 1
    private struct PanelState {
        let board: String?
        let cards: Set<String>
        let arrows: Set<String>
        let anchor: String?
        let query: String
    }
    private var savedState: PanelState?
    private var pendingIssues: [SaveReport] = []

    var isPresented: Bool {
        guard let panel else { return false }
        return panel.isVisible && !panel.isMiniaturized && !NSApp.isHidden
    }

    var canvas: CanvasView? { root?.canvas }
    var sidebar: SidebarView? { root?.sidebar }

    init(bridge: CoreBridge) {
        self.bridge = bridge
        super.init()
        bridge.onSaveIssues = { [weak self] reports in
            guard let self else { return }
            if self.isPresented {
                self.handleSaveIssues(reports)
            } else {
                self.pendingIssues.append(contentsOf: reports)
            }
        }
    }

    // MARK: Mostrar y ocultar

    func toggle() {
        if let panel, panel.isVisible, panel.isKeyWindow {
            hide()
        } else {
            show()
        }
    }

    func show(on target: NSScreen? = nil) {
        bridge.core.scanForChanges()
        releaseTimer?.invalidate()
        releaseTimer = nil
        if NSApp.isHidden {
            NSApp.unhideWithoutActivation()
        }
        let alreadyLoaded = panel != nil
        let panel = ensurePanel()
        let wasMinimized = panel.isMiniaturized
        let wasVisible = panel.isVisible || wasMinimized
        if wasMinimized {
            panel.deminiaturize(nil)
        }
        if !wasVisible {
            position(panel, on: target)
        }
        panel.level = Prefs.shared.alwaysOnTop ? .floating : .normal
        panel.orderFrontRegardless()
        panel.makeKey()
        activateApp()
        if !wasVisible {
            if alreadyLoaded {
                refreshFromDisk()
            }
            if !pendingIssues.isEmpty {
                let reports = pendingIssues
                pendingIssues.removeAll()
                handleSaveIssues(reports)
            }
            if let canvas, !(panel.firstResponder is NSText) {
                panel.makeFirstResponder(canvas)
            }
        }
    }

    func hide() {
        guard let panel, panel.isVisible else { return }
        canvas?.finishInteraction()
        panel.makeFirstResponder(nil)
        saveViewport()
        Prefs.shared.panelFrame = panel.frame
        panel.orderOut(nil)
        sidebar?.cancelSearch()
        bridge.saveInBackground()
        scheduleRelease()
        // Si Nexo estaba delante, el foco vuelve a la app de antes, salvo que
        // quede otra ventana de Nexo abierta (Ajustes).
        if NSApp.isFrontmost, !NSApp.windows.contains(where: { $0.isVisible && $0.canBecomeMain }) {
            NSApp.hide(nil)
        }
    }

    func prepareForQuit() {
        canvas?.finishInteraction()
        saveViewport()
        if let panel, panel.isVisible {
            Prefs.shared.panelFrame = panel.frame
        }
        bridge.flushNow()
    }

    private func ensurePanel() -> FloatingPanel {
        if let panel { return panel }
        let panel = FloatingPanel(contentRect: NSRect(x: 0, y: 0, width: 920, height: 620))
        panel.delegate = self
        panel.onKeyEquivalent = { [weak self] event in self?.handleKeyEquivalent(event) ?? false }
        panel.onClose = { [weak self] in self?.hide() }
        panel.onZoomGesture = { [weak self] event in self?.zoomGesture(event) }
        panel.onInteraction = { [weak self] in self?.bringToFront() }
        let root = RootView(controller: self, bridge: bridge)
        panel.contentView = root
        self.panel = panel
        self.root = root
        root.setSidebarVisible(Prefs.shared.sidebarVisible)
        root.topBar.setPinned(Prefs.shared.alwaysOnTop)
        openInitialBoard()
        if let state = savedState, state.board == currentBoard, let model = root.canvas.model {
            root.canvas.selectedCards = state.cards.filter { model.cards[$0] != nil }
            root.canvas.selectedArrows = state.arrows.filter { model.arrows[$0] != nil }
            root.canvas.anchorCard = state.anchor.flatMap { model.cards[$0] != nil ? $0 : nil }
            root.sidebar.restoreSearch(state.query)
        }
        savedState = nil
        return panel
    }

    /// En la pantalla donde está el ratón, con el tamaño que tenía.
    private func position(_ panel: NSPanel, on target: NSScreen?) {
        let mouse = NSEvent.mouseLocation
        let screen = target ?? NSScreen.screens.first { $0.frame.contains(mouse) } ?? NSScreen.main ?? NSScreen.screens[0]
        let visible = screen.visibleFrame
        var frame = Prefs.shared.panelFrame ?? NSRect(x: 0, y: 0, width: 920, height: 620)
        frame.size.width = min(max(frame.width, 520), visible.width)
        frame.size.height = min(max(frame.height, 360), visible.height)
        if !visible.contains(frame) {
            frame.origin.x = visible.midX - frame.width / 2
            frame.origin.y = visible.midY - frame.height / 2 + visible.height * 0.05
            frame.origin.y = min(frame.origin.y, visible.maxY - frame.height)
        }
        panel.setFrame(frame, display: false)
    }

    private func scheduleRelease() {
        releaseTimer?.invalidate()
        releaseTimer = Timer.scheduledTimer(withTimeInterval: PanelController.releaseDelay, repeats: false) { [weak self] _ in
            self?.releasePanel()
        }
    }

    private func releasePanel() {
        releaseTimer = nil
        guard let panel, !panel.isVisible, !panel.isMiniaturized, let root else { return }
        let canvas = root.canvas
        savedState = PanelState(board: currentBoard, cards: canvas.selectedCards, arrows: canvas.selectedArrows,
                                anchor: canvas.anchorCard, query: root.sidebar.query)
        canvas.unload()
        // Conserva el historial de deshacer y cualquier cambio pendiente en Rust.
        bridge.core.trimMemory()
        root.banner.dismiss()
        panel.delegate = nil
        panel.contentView = nil
        // Solo con orderOut AppKit conserva la ventana y sus búferes de dibujo;
        // close() la retira de verdad (isReleasedWhenClosed es false).
        panel.close()
        self.panel = nil
        self.root = nil
    }

    func windowDidResize(_ notification: Notification) {
        if let panel, panel.isVisible {
            Prefs.shared.panelFrame = panel.frame
        }
    }

    func windowDidMove(_ notification: Notification) {
        if let panel, panel.isVisible {
            Prefs.shared.panelFrame = panel.frame
        }
    }

    // MARK: Tableros

    @discardableResult
    func reloadBoards() -> [BoardInfo] {
        do {
            let boards = try bridge.core.listBoards()
            sidebar?.setBoards(boards)
            return boards
        } catch {
            showBanner(error.nexoMessage)
            return []
        }
    }

    private func openInitialBoard() {
        var boards = reloadBoards()
        if boards.isEmpty, let inbox = try? bridge.core.createBoard(title: "Bandeja") {
            boards = [inbox]
            sidebar?.setBoards(boards)
        }
        let preferred = [currentBoard, Prefs.shared.lastBoard].compactMap { $0 }
        let target = preferred.first { id in boards.contains { $0.id == id } } ?? boards.first?.id
        currentBoard = nil
        if let target {
            open(board: target)
        }
    }

    func open(board id: String, focusCard: String? = nil) {
        guard let canvas else { return }
        if id == currentBoard, canvas.model?.id == id {
            if let focusCard { canvas.focus(card: focusCard) }
            return
        }
        canvas.endEditing()
        saveViewport()
        bridge.saveInBackground()
        do {
            // Un tablero con historial puede seguir en memoria tras liberar la vista.
            let snapshot = try bridge.core.refreshFromDisk(board: id) ?? bridge.core.openBoard(board: id)
            canvas.load(snapshot, viewport: Prefs.shared.viewport(for: id))
            currentBoard = id
            Prefs.shared.lastBoard = id
            root?.topBar.title = snapshot.info.title
            panel?.title = "Nexo — \(snapshot.info.title)"
            sidebar?.currentBoard = id
            if let focusCard {
                canvas.focus(card: focusCard)
            }
        } catch {
            showBanner(error.nexoMessage)
            reloadBoards()
        }
    }

    func createBoard() {
        do {
            let info = try bridge.core.createBoard(title: "Tablero nuevo")
            sidebar?.clearSearch()
            reloadBoards()
            open(board: info.id)
            if !(root?.sidebarVisible ?? true) {
                toggleSidebar()
            }
            sidebar?.beginRename(info.id)
        } catch {
            showBanner(error.nexoMessage)
        }
    }

    func renameBoard(_ id: String, to title: String) {
        let clean = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, clean != id else {
            reloadBoards()
            return
        }
        if id == currentBoard {
            canvas?.endEditing()
        }
        guard !bridge.flushNow().contains(where: { !$0.saved }) else { return }
        do {
            let info = try bridge.core.renameBoard(board: id, title: clean)
            Prefs.shared.moveViewport(from: id, to: info.id)
            if id == currentBoard {
                currentBoard = info.id
                Prefs.shared.lastBoard = info.id
                canvas?.renameModel(to: info.id, title: info.title)
                root?.topBar.title = info.title
                panel?.title = "Nexo — \(info.title)"
            }
            reloadBoards()
            sidebar?.currentBoard = currentBoard
        } catch {
            showBanner(error.nexoMessage)
            reloadBoards()
        }
    }

    /// Va a `.papelera/` dentro de la carpeta de notas: se puede recuperar.
    func trashBoard(_ id: String) {
        if id == currentBoard {
            canvas?.endEditing()
        }
        guard !bridge.flushNow().contains(where: { !$0.saved }) else { return }
        do {
            try bridge.core.trashBoard(board: id)
            Prefs.shared.moveViewport(from: id, to: "")
            if id == currentBoard {
                currentBoard = nil
                canvas?.unload()
                openInitialBoard()
            } else {
                reloadBoards()
            }
            sidebar?.currentBoard = currentBoard
            let trash = URL(fileURLWithPath: bridge.dataDir).appendingPathComponent(".papelera")
            showBanner("«\(id)» se movió a la papelera de Nexo.", actionTitle: "Mostrar") {
                NSWorkspace.shared.open(trash)
            }
        } catch {
            showBanner(error.nexoMessage)
        }
    }

    func revealInFinder(_ id: String) {
        NSWorkspace.shared.activateFileViewerSelecting([bridge.fileURL(of: id)])
    }

    /// Si el archivo cambió fuera de Nexo (p. ej. en Obsidian), se vuelve a leer.
    private func refreshFromDisk() {
        reloadBoards()
        guard let id = currentBoard, let canvas else { return }
        do {
            if let snapshot = try bridge.core.refreshFromDisk(board: id) {
                canvas.reload(snapshot)
            }
        } catch {
            showBanner(error.nexoMessage)
        }
    }

    // El motor descarta la caché cuando instala una revisión remota. La vista
    // conserva la selección y el encuadre si el tablero sigue disponible.
    func refreshAfterSync(conflict: Bool) {
        guard let canvas else { return }
        let boards = reloadBoards()
        if let id = currentBoard, boards.contains(where: { $0.id == id }) {
            do {
                canvas.reload(try bridge.core.openBoard(board: id))
            } catch {
                showBanner(error.nexoMessage)
            }
        } else {
            canvas.unload()
            currentBoard = nil
            if let first = boards.first { open(board: first.id) }
        }
        if conflict {
            showBanner("Otra edición quedó guardada en un tablero «Conflicto».")
        }
    }

    private func handleSaveIssues(_ reports: [SaveReport]) {
        for report in reports {
            if let copy = report.conflictCopy {
                showBanner("«\(report.board)» cambió fuera de Nexo. Tus cambios quedaron en «\(copy)».",
                           actionTitle: "Abrir copia") { [weak self] in
                    self?.open(board: copy)
                }
                if report.board == currentBoard, let snapshot = try? bridge.core.openBoard(board: report.board) {
                    canvas?.reload(snapshot)
                }
            } else if let error = report.error {
                showBanner("No se pudo guardar «\(report.board)»: \(error)")
            }
        }
        reloadBoards()
    }

    func switchFolder(to path: String) throws {
        canvas?.endEditing()
        saveViewport()
        try bridge.switchFolder(to: path)
        Prefs.shared.dataDir = path
        savedState = nil
        pendingIssues.removeAll()
        currentBoard = nil
        Prefs.shared.lastBoard = nil
        if panel != nil {
            canvas?.unload()
            openInitialBoard()
        }
    }

    private func saveViewport() {
        guard let id = currentBoard, let canvas, canvas.model?.id == id else { return }
        Prefs.shared.setViewport(canvas.origin, canvas.scale, for: id)
    }

    // MARK: Interfaz

    func showBanner(_ text: String, actionTitle: String? = nil, action: (() -> Void)? = nil) {
        root?.banner.show(text, actionTitle: actionTitle, action: action)
    }

    func toggleSidebar() {
        guard let root else { return }
        let visible = !root.sidebarVisible
        Prefs.shared.sidebarVisible = visible
        root.setSidebarVisible(visible)
        if !visible, panel?.firstResponder is NSText, canvas?.session == nil {
            panel?.makeFirstResponder(canvas)
        }
    }

    func toggleAlwaysOnTop() {
        setAlwaysOnTop(!Prefs.shared.alwaysOnTop)
    }

    func setAlwaysOnTop(_ on: Bool) {
        Prefs.shared.alwaysOnTop = on
        panel?.level = on ? .floating : .normal
        root?.topBar.setPinned(on)
    }

    func focusSearch() {
        guard let root else { return }
        if !root.sidebarVisible {
            toggleSidebar()
        }
        canvas?.endEditing()
        root.sidebar.focusSearch()
    }

    func focusCanvas() {
        if let canvas {
            panel?.makeFirstResponder(canvas)
        }
    }

    func moreMenu() -> NSMenu {
        let menu = NSMenu()
        menu.addItem(ActionItem("Nuevo tablero", key: "n", modifiers: [.command, .shift]) { [weak self] in self?.createBoard() })
        menu.addItem(ActionItem("Ordenar tarjetas", key: "o", modifiers: [.command, .shift]) { [weak self] in self?.canvas?.arrange() })
        menu.addItem(ActionItem("Pegar como lista", key: "v") { [weak self] in self?.canvas?.pasteList() })
        menu.addItem(ActionItem("Lista de verificación", key: "l", modifiers: [.command, .shift]) { [weak self] in
            self?.canvas?.toggleChecklist()
        })
        menu.addItem(.separator())
        menu.addItem(ActionItem("Ver todo el tablero", key: "1") { [weak self] in self?.canvas?.zoomToFit() })
        menu.addItem(ActionItem("Tamaño real", key: "0") { [weak self] in self?.canvas?.zoomTo(1) })
        menu.addItem(.separator())
        menu.addItem(ActionItem("Atajos de teclado") { [weak self] in self?.showShortcutsHelp() })
        menu.addItem(ActionItem("Abrir carpeta de notas", modifiers: []) { [weak self] in
            guard let self else { return }
            NSWorkspace.shared.open(URL(fileURLWithPath: self.bridge.dataDir))
        })
        menu.addItem(ActionItem("Ajustes…", key: ",") { [weak self] in self?.openSettings?() })
        menu.addItem(.separator())
        menu.addItem(ActionItem("Salir de Nexo", modifiers: []) { NSApp.terminate(nil) })
        return menu
    }

    func showShortcutsHelp() {
        let text = """
        Doble clic en vacío: nueva idea  ·  ↩ o doble clic: editar
        Tab: idea conectada  ·  ⇧Tab: idea hermana  ·  Esc: terminar
        Arrastra un punto del borde hasta otra tarjeta para unirlas
        ⌘V: pegar lista (la sangría se vuelve flecha)  ·  ⇧⌘O: ordenar
        ⇧⌘L: casillas  ·  «- » al empezar: viñeta  ·  ↩ continúa la lista
        ⌘N: nueva idea  ·  ⇧⌘N: nuevo tablero  ·  ⌘D: duplicar  ·  ⌘F: buscar
        Flechas: moverse entre tarjetas  ·  ⌥ + flechas: mover la tarjeta
        Pellizco, ⌘ + rueda o ⌘+ / ⌘-: zoom  ·  ⌘1: ver todo
        Espacio + arrastrar: desplazar el lienzo
        """
        root?.banner.show(text, seconds: 30, lines: 0)
    }

    // MARK: Pellizco

    /// Pellizco o doble toque que llega al panel: siempre hace zoom en el lienzo.
    private func zoomGesture(_ event: NSEvent) {
        guard let canvas else { return }
        if event.type == .smartMagnify {
            canvas.smartZoom(at: event.locationInWindow)
        } else {
            canvas.pinch(event.magnification, at: event.locationInWindow)
        }
    }

    // MARK: Nexo delante

    /// macOS manda el pellizco del trackpad solo a la app que está delante, no a la
    /// ventana con el foco del teclado (el desplazamiento sí va a la que está bajo
    /// el puntero). El panel se abre sin activar Nexo para no cambiar de escritorio,
    /// así que al usarlo (clic o dos dedos sobre él) Nexo pasa delante.
    private func bringToFront() {
        guard let panel, panel.isVisible else { return }
        if !panel.isKeyWindow {
            panel.makeKey()
        }
        activateApp()
    }

    /// Activar Nexo no cambia de escritorio: es una app sin Dock y su panel ya está
    /// en el escritorio actual. Desde macOS 14 es una petición que macOS puede
    /// rechazar; entonces el pellizco no llega hasta que la acepte.
    private func activateApp() {
        guard !NSApp.isFrontmost else { return }
        NSApp.activate()
    }

    // MARK: Atajos con ⌘ (el panel no activa la app, así que se atienden aquí)

    private func handleKeyEquivalent(_ event: NSEvent) -> Bool {
        guard event.type == .keyDown else { return false }
        let flags = event.modifierFlags.intersection([.command, .shift, .option, .control])
        let key = (event.charactersIgnoringModifiers ?? "").lowercased()
        if flags == [.command, .control], key == "s" {
            toggleSidebar()
            return true
        }
        guard flags == .command || flags == [.command, .shift] else { return false }
        let shift = flags.contains(.shift)
        switch key {
        case "n":
            if shift { createBoard() } else { canvas?.newCardAtCenter() }
        case "f":
            focusSearch()
        case "d" where !shift:
            canvas?.duplicateSelection()
        case "o" where shift:
            canvas?.arrange()
        case "l" where shift:
            canvas?.toggleChecklist()
        case "=", "+":
            canvas?.zoomStep(in: true)
        case "-":
            canvas?.zoomStep(in: false)
        case "0":
            canvas?.zoomTo(1)
        case "1":
            canvas?.zoomToFit()
        case "w", "q", "h":
            hide()
        case ",":
            openSettings?()
        case "x" where !shift:
            return send(#selector(NSText.cut(_:)))
        case "c" where !shift:
            return send(#selector(NSText.copy(_:)))
        case "v" where !shift:
            return send(#selector(NSText.paste(_:)))
        case "a" where !shift:
            return send(#selector(NSText.selectAll(_:)))
        case "z":
            return send(shift ? #selector(CanvasView.redo(_:)) : #selector(CanvasView.undo(_:)))
        default:
            return false
        }
        return true
    }

    private func send(_ action: Selector) -> Bool {
        guard let responder = panel?.firstResponder else { return false }
        return responder.tryToPerform(action, with: nil)
    }
}
