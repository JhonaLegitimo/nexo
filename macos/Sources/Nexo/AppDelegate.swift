import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    private(set) var bridge: CoreBridge!
    private(set) var panel: PanelController!
    private var statusItem: StatusItemController!
    private var hotKey: HotKey!
    private var hotCorner: HotCorner!
    private var settings: SettingsWindowController?
    private var syncTimer: Timer?
    private var lastSync: SyncStatus?
    private(set) var syncError: String?
    /// `false` si macOS rechazó el atajo guardado.
    private(set) var hotKeyRegistered = true

    func applicationDidFinishLaunching(_ notification: Notification) {
        installMainMenu()
        bridge = openCore()
        panel = PanelController(bridge: bridge)
        panel.openSettings = { [weak self] in self?.showSettings() }
        resumeSync()
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(didWake(_:)), name: NSWorkspace.didWakeNotification, object: nil
        )
        statusItem = StatusItemController(app: self)
        hotKey = HotKey { [weak self] in self?.panel.toggle() }
        applyShortcut(Prefs.shared.shortcut)
        hotCorner = HotCorner(position: Prefs.shared.hotCorner, panel: panel)
        if !Prefs.shared.launchedBefore {
            Prefs.shared.launchedBefore = true
            panel.show()
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        NSWorkspace.shared.notificationCenter.removeObserver(self)
        syncTimer?.invalidate()
        panel?.prepareForQuit()
    }

    @objc private func didWake(_ notification: Notification) {
        if bridge.core.syncStatus().phase != "local" { bridge.core.syncNow() }
    }

    func resumeSync() {
        lastSync = nil
        syncError = nil
        do {
            try bridge.core.resumeSync()
        } catch {
            syncError = error.nexoMessage
        }
        observeSync()
    }

    // Solo se consulta el estado local. El servidor notifica los cambios por WebSocket.
    func observeSync() {
        syncTimer?.invalidate()
        refreshSync()
        guard bridge.core.syncStatus().phase != "local" else { return }
        let timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            self?.refreshSync()
        }
        timer.tolerance = 0.25
        syncTimer = timer
    }

    private func refreshSync() {
        let state = bridge.core.syncStatus()
        guard state != lastSync else { return }
        if state.phase != "local" { syncError = nil }
        settings?.syncChanged(state)
        if state.generation != (lastSync?.generation ?? 0) {
            guard panel.canvas?.isInteracting != true, !bridge.core.hasUnsaved() else { return }
            panel.refreshAfterSync(conflict: state.conflicts > (lastSync?.conflicts ?? 0))
        }
        lastSync = state
    }

    /// Abrir Nexo otra vez (Finder, Spotlight) muestra el panel.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        panel.show()
        return false
    }

    private func openCore() -> CoreBridge {
        do {
            return try CoreBridge(dataDir: Prefs.shared.dataDir)
        } catch {
            let fallback = Prefs.defaultDataDir
            if Prefs.shared.dataDir != fallback, let bridge = try? CoreBridge(dataDir: fallback) {
                Prefs.shared.dataDir = fallback
                return bridge
            }
            let alert = NSAlert()
            alert.messageText = "Nexo no pudo abrir la carpeta de notas"
            alert.informativeText = error.nexoMessage
            NSApp.activate()
            alert.runModal()
            exit(1)
        }
    }

    // MARK: Acciones compartidas (menú de la barra, ajustes)

    @discardableResult
    func applyShortcut(_ shortcut: Shortcut) -> Bool {
        hotKeyRegistered = hotKey.register(shortcut)
        return hotKeyRegistered
    }

    /// Durante la grabación de un atajo nuevo, el actual no debe abrir el panel.
    func suspendHotKey(_ suspend: Bool) {
        if suspend {
            hotKey.unregister()
        } else {
            applyShortcut(Prefs.shared.shortcut)
        }
    }

    func setHotCorner(_ position: HotCornerPosition) {
        Prefs.shared.hotCorner = position
        hotCorner.position = position
    }

    func newIdea() {
        panel.show()
        panel.canvas?.newCardAtCenter()
    }

    func openDataFolder() {
        NSWorkspace.shared.open(URL(fileURLWithPath: bridge.dataDir))
    }

    @objc func showSettings() {
        if settings == nil {
            settings = SettingsWindowController(app: self)
        }
        settings?.present()
    }

    // MARK: Menú principal (oculto; da ⌘C, ⌘V, ⌘Z a los campos de texto)

    private func installMainMenu() {
        let main = NSMenu()

        let appItem = NSMenuItem()
        main.addItem(appItem)
        let appMenu = NSMenu(title: "Nexo")
        appMenu.addItem(withTitle: "Ajustes…", action: #selector(showSettings), keyEquivalent: ",").target = self
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Salir de Nexo", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu

        let editItem = NSMenuItem()
        main.addItem(editItem)
        let edit = NSMenu(title: "Edición")
        edit.addItem(withTitle: "Deshacer", action: #selector(CanvasView.undo(_:)), keyEquivalent: "z")
        let redo = edit.addItem(withTitle: "Rehacer", action: #selector(CanvasView.redo(_:)), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cortar", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copiar", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Pegar", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Seleccionar todo", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = edit

        let windowItem = NSMenuItem()
        main.addItem(windowItem)
        let window = NSMenu(title: "Ventana")
        window.addItem(withTitle: "Minimizar", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        windowItem.submenu = window

        NSApp.mainMenu = main
    }
}
