import AppKit
import ServiceManagement

/// Ajustes: atajo, esquina activa, carpeta de notas, inicio de sesión y fijar.
final class SettingsWindowController: NSWindowController, NSWindowDelegate, NSTextFieldDelegate {
    private weak var app: AppDelegate?
    private let recorder = ShortcutRecorder()
    private let shortcutNote = NSTextField(wrappingLabelWithString: "")
    private let cornerPopup = NSPopUpButton()
    private let cornerNote = NSTextField(wrappingLabelWithString: "")
    private let cornerSettingsButton = NSButton(title: "Abrir Esquinas activas…", target: nil, action: nil)
    private let folderLabel = NSTextField(labelWithString: "")
    private let server = NSTextField()
    private let syncNote = NSTextField(wrappingLabelWithString: "")
    private let link = NSButton(title: "Vincular por correo…", target: nil, action: nil)
    private let confirm = NSButton(title: "Confirmar vinculación", target: nil, action: nil)
    private let disconnect = NSButton(title: "Desvincular", target: nil, action: nil)
    private let retry = NSButton(title: "Sincronizar ahora", target: nil, action: nil)
    private var fingerprint: String?
    private let loginCheckbox = NSButton(checkboxWithTitle: "Abrir Nexo al iniciar sesión", target: nil, action: nil)
    private let loginNote = NSTextField(wrappingLabelWithString: "")
    private let pinCheckbox = NSButton(checkboxWithTitle: "Mantener el panel encima de las demás ventanas", target: nil, action: nil)

    init(app: AppDelegate) {
        // El contenido llega hasta arriba, bajo la barra de título, para que el
        // fondo de Nexo cubra toda la ventana.
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 578),
                              styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
        window.titlebarAppearsTransparent = true
        window.title = "Ajustes de Nexo"
        window.isReleasedWhenClosed = false
        window.level = .floating
        window.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        super.init(window: window)
        self.app = app
        window.delegate = self
        build()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    func present() {
        refresh()
        window?.center()
        NSApp.activate()
        window?.makeKeyAndOrderFront(nil)
    }

    private func build() {
        guard let content = window?.contentView else { return }
        let backdrop = BackdropView(frame: content.bounds)
        backdrop.autoresizingMask = [.width, .height]
        content.addSubview(backdrop)

        recorder.onRecordingChange = { [weak self] recording in self?.app?.suspendHotKey(recording) }
        recorder.onChange = { [weak self] shortcut in self?.shortcutChanged(shortcut) }
        let resetShortcut = NSButton(title: "Restablecer", target: self, action: #selector(resetShortcut))
        resetShortcut.bezelStyle = .rounded
        let shortcutRow = NSStackView(views: [recorder, resetShortcut])
        shortcutRow.spacing = 8
        shortcutNote.font = .systemFont(ofSize: 11)
        shortcutNote.textColor = .secondaryLabelColor

        for position in HotCornerPosition.allCases {
            cornerPopup.addItem(withTitle: position.title)
            cornerPopup.lastItem?.tag = position.rawValue
        }
        cornerPopup.target = self
        cornerPopup.action = #selector(cornerChanged)
        cornerNote.font = .systemFont(ofSize: 11)
        cornerNote.textColor = .secondaryLabelColor
        cornerSettingsButton.bezelStyle = .rounded
        cornerSettingsButton.controlSize = .small
        cornerSettingsButton.target = self
        cornerSettingsButton.action = #selector(openSystemCorners)

        folderLabel.lineBreakMode = .byTruncatingMiddle
        folderLabel.font = .systemFont(ofSize: 12)
        folderLabel.textColor = .secondaryLabelColor
        let changeFolder = NSButton(title: "Cambiar…", target: self, action: #selector(changeFolder))
        changeFolder.bezelStyle = .rounded
        let showFolder = NSButton(title: "Mostrar en Finder", target: self, action: #selector(showFolder))
        showFolder.bezelStyle = .rounded
        let folderButtons = NSStackView(views: [changeFolder, showFolder])
        folderButtons.spacing = 8

        server.placeholderString = "https://nexo-sync.ejemplo.workers.dev"
        server.delegate = self
        server.lineBreakMode = .byTruncatingMiddle
        server.stringValue = Bundle.main.object(forInfoDictionaryKey: "NexoSyncURL") as? String ?? ""
        syncNote.font = .systemFont(ofSize: 11)
        syncNote.textColor = .secondaryLabelColor
        for button in [link, confirm, retry, disconnect] {
            button.bezelStyle = .rounded
            button.target = self
            button.applyGlassStyle()
        }
        link.action = #selector(linkDevice)
        confirm.action = #selector(confirmDevice)
        retry.action = #selector(syncNow)
        disconnect.action = #selector(disconnectDevice)
        let syncButtons = NSStackView(views: [link, confirm, retry, disconnect])
        syncButtons.spacing = 6
        syncButtons.alignment = .centerY

        loginCheckbox.target = self
        loginCheckbox.action = #selector(loginChanged)
        loginNote.font = .systemFont(ofSize: 11)
        loginNote.textColor = .secondaryLabelColor
        pinCheckbox.target = self
        pinCheckbox.action = #selector(pinChanged)

        let footer = NSTextField(wrappingLabelWithString:
            "Tus tableros son archivos .canvas (JSON Canvas) en una carpeta normal: también los abre Obsidian.")
        footer.font = .systemFont(ofSize: 11)
        footer.textColor = .tertiaryLabelColor

        let grid = NSGridView(views: [
            [label("Atajo para abrir Nexo:"), shortcutRow],
            [NSGridCell.emptyContentView, shortcutNote],
            [label("Esquina activa:"), cornerPopup],
            [NSGridCell.emptyContentView, cornerNote],
            [NSGridCell.emptyContentView, cornerSettingsButton],
            [label("Carpeta de notas:"), folderLabel],
            [NSGridCell.emptyContentView, folderButtons],
            [label("General:"), loginCheckbox],
            [NSGridCell.emptyContentView, loginNote],
            [NSGridCell.emptyContentView, pinCheckbox],
            [label("Sincronización:"), server],
            [NSGridCell.emptyContentView, syncNote],
            [NSGridCell.emptyContentView, syncButtons],
        ])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowAlignment = .firstBaseline
        grid.rowSpacing = 8
        grid.columnSpacing = 10
        grid.column(at: 1).width = 380
        for row in [1, 3, 8] {
            grid.row(at: row).topPadding = -4
        }
        for row in [2, 5, 7, 10] {
            grid.row(at: row).topPadding = 10
        }

        let stack = NSStackView(views: [grid, footer])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 18
        stack.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(stack)
        for button in [resetShortcut, cornerSettingsButton, changeFolder, showFolder] {
            button.applyGlassStyle()
        }
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: content.safeAreaLayoutGuide.topAnchor, constant: 20),
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 24),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -24),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: content.bottomAnchor, constant: -20),
            footer.widthAnchor.constraint(equalTo: stack.widthAnchor),
        ])
    }

    private func label(_ text: String) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.alignment = .right
        return field
    }

    private func refresh() {
        guard let app else { return }
        recorder.shortcut = Prefs.shared.shortcut
        shortcutNote.stringValue = app.hotKeyRegistered
            ? "Funciona en cualquier escritorio y sobre apps a pantalla completa. Debe incluir ⌘ o ⌃."
            : "⚠︎ macOS no aceptó este atajo (quizá lo usa otra app). Elige otro."
        cornerPopup.selectItem(withTag: Prefs.shared.hotCorner.rawValue)
        updateCornerNote()
        folderLabel.stringValue = (app.bridge.dataDir as NSString).abbreviatingWithTildeInPath
        folderLabel.toolTip = app.bridge.dataDir
        loginCheckbox.state = SMAppService.mainApp.status == .enabled ? .on : .off
        updateLoginNote()
        pinCheckbox.state = Prefs.shared.alwaysOnTop ? .on : .off
        syncChanged(app.bridge.core.syncStatus())
        if let error = app.syncError { syncNote.stringValue = error }
    }

    func syncChanged(_ state: SyncStatus) {
        let linked = state.phase != "local" && state.phase != "auth"
        if state.phase == "online" { fingerprint = nil }
        if !state.server.isEmpty && (linked || server.stringValue.isEmpty) { server.stringValue = state.server }
        server.isEditable = !linked
        retry.isHidden = !linked
        link.isHidden = linked
        confirm.isHidden = fingerprint == nil || linked
        disconnect.isHidden = state.phase == "local" || fingerprint != nil && !linked
        if let fingerprint, !linked {
            syncNote.stringValue = "Verifica que el navegador muestre \(fingerprint). Autoriza el equipo y confirma aquí para sincronizar todos los tableros."
        } else {
            syncNote.stringValue = state.message + (linked ? "" : ". Se sincronizarán todos tus tableros con este servidor.")
        }
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSTextField, field === server, let app else { return }
        fingerprint = nil
        syncChanged(app.bridge.core.syncStatus())
    }

    @objc private func syncNow() {
        app?.bridge.core.syncNow()
    }

    @objc private func linkDevice() {
        guard let app else { return }
        fingerprint = nil
        confirm.isHidden = true
        do {
            let request = try app.bridge.core.prepareLink(server: server.stringValue)
            guard let url = URL(string: request.url), NSWorkspace.shared.open(url) else {
                syncNote.stringValue = "No se pudo abrir el navegador."
                return
            }
            fingerprint = request.fingerprint
            syncChanged(app.bridge.core.syncStatus())
        } catch { syncNote.stringValue = error.nexoMessage }
    }

    @objc private func confirmDevice() {
        guard let app, fingerprint != nil else { return }
        do {
            try app.bridge.core.confirmLink()
            app.observeSync()
        } catch { syncNote.stringValue = error.nexoMessage }
    }

    @objc private func disconnectDevice() {
        guard let app else { return }
        do {
            try app.bridge.core.disconnectSync()
            fingerprint = nil
            app.observeSync()
        } catch { syncNote.stringValue = error.nexoMessage }
    }

    private func updateCornerNote() {
        let position = Prefs.shared.hotCorner
        if position == .none {
            cornerNote.stringValue = "Elige una esquina para abrir Nexo al mantener el puntero allí 1,5 segundos."
            cornerSettingsButton.isHidden = true
        } else if let action = position.systemAction {
            cornerNote.stringValue = "⚠︎ macOS también usa esa esquina para «\(action)». Quítala en Ajustes del Sistema › Escritorio y Dock › Esquinas activas para que no se abran las dos cosas."
            cornerSettingsButton.isHidden = false
        } else {
            cornerNote.stringValue = "Mantén el puntero 1,5 segundos para abrir Nexo. Retíralo para cancelar. Para ocultarlo, vuelve brevemente a la esquina."
            cornerSettingsButton.isHidden = true
        }
    }

    private func updateLoginNote() {
        switch SMAppService.mainApp.status {
        case .requiresApproval:
            loginNote.stringValue = "Falta aprobarlo en Ajustes del Sistema › General › Ítems de inicio."
        default:
            loginNote.stringValue = ""
        }
    }

    // MARK: Acciones

    private func shortcutChanged(_ shortcut: Shortcut) {
        guard let app else { return }
        let previous = Prefs.shared.shortcut
        Prefs.shared.shortcut = shortcut
        if !app.applyShortcut(shortcut) {
            Prefs.shared.shortcut = previous
            app.applyShortcut(previous)
            recorder.shortcut = previous
            shortcutNote.stringValue = "⚠︎ macOS no aceptó \(shortcut.display) (quizá lo usa otra app). Se mantiene \(previous.display)."
            return
        }
        refresh()
    }

    @objc private func resetShortcut() {
        shortcutChanged(.standard)
    }

    @objc private func cornerChanged() {
        let position = HotCornerPosition(rawValue: cornerPopup.selectedTag()) ?? .none
        app?.setHotCorner(position)
        updateCornerNote()
    }

    @objc private func openSystemCorners() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.Desktop-Settings.extension") {
            NSWorkspace.shared.open(url)
        }
    }

    @objc private func changeFolder() {
        guard let window, let app else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Usar esta carpeta"
        panel.message = "Elige la carpeta donde Nexo guarda los tableros (.canvas)."
        panel.directoryURL = URL(fileURLWithPath: app.bridge.dataDir)
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self, let app = self.app else { return }
            do {
                try app.panel.switchFolder(to: url.path)
                self.fingerprint = nil
                app.resumeSync()
                self.refresh()
            } catch {
                let alert = NSAlert()
                alert.messageText = "No se pudo usar esa carpeta"
                alert.informativeText = error.nexoMessage
                alert.beginSheetModal(for: window)
            }
        }
    }

    @objc private func showFolder() {
        app?.openDataFolder()
    }

    @objc private func loginChanged() {
        do {
            if loginCheckbox.state == .on {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
            updateLoginNote()
        } catch {
            loginCheckbox.state = SMAppService.mainApp.status == .enabled ? .on : .off
            loginNote.stringValue = "macOS no lo permitió (\(error.localizedDescription)). Puedes añadir Nexo a mano en Ajustes del Sistema › General › Ítems de inicio."
        }
    }

    @objc private func pinChanged() {
        app?.panel.setAlwaysOnTop(pinCheckbox.state == .on)
    }

    func windowWillClose(_ notification: Notification) {
        if recorder.isRecording {
            recorder.cancel()
        }
    }
}

/// Botón que graba un atajo nuevo con la siguiente combinación de teclas.
final class ShortcutRecorder: NSButton {
    var shortcut: Shortcut = .standard {
        didSet { if !isRecording { title = shortcut.display } }
    }

    var onChange: ((Shortcut) -> Void)?
    var onRecordingChange: ((Bool) -> Void)?
    private var monitor: Any?
    private(set) var isRecording = false

    init() {
        super.init(frame: .zero)
        bezelStyle = .rounded
        applyGlassStyle()
        title = shortcut.display
        target = self
        action = #selector(toggleRecording)
        widthAnchor.constraint(greaterThanOrEqualToConstant: 170).isActive = true
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    @objc private func toggleRecording() {
        isRecording ? cancel() : start()
    }

    private func start() {
        isRecording = true
        onRecordingChange?(true)
        title = "Pulsa el atajo… (Esc cancela)"
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            if Int(event.keyCode) == 53 { // Esc
                self.cancel()
                return nil
            }
            if let shortcut = Shortcut(event: event) {
                self.stop()
                self.shortcut = shortcut
                self.onChange?(shortcut)
            } else {
                NSSound.beep()
                self.title = "Incluye ⌘ o ⌃ (Esc cancela)"
            }
            return nil
        }
    }

    func cancel() {
        stop()
        title = shortcut.display
    }

    private func stop() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
        }
        monitor = nil
        if isRecording {
            isRecording = false
            onRecordingChange?(false)
        }
        title = shortcut.display
    }
}
