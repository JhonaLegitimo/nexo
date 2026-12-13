import AppKit

/// Icono en la barra de menús: clic para mostrar/ocultar, clic derecho para el menú.
final class StatusItemController: NSObject {
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private weak var app: AppDelegate?

    init(app: AppDelegate) {
        self.app = app
        super.init()
        if let button = item.button {
            button.image = StatusItemController.icon()
            button.toolTip = "Nexo"
            button.target = self
            button.action = #selector(clicked)
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        }
    }

    @objc private func clicked() {
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true {
            showMenu()
        } else {
            app?.panel.toggle()
        }
    }

    private func showMenu() {
        guard let app else { return }
        let menu = NSMenu()
        let shortcut = Prefs.shared.shortcut.display
        menu.addItem(ActionItem("Mostrar Nexo (\(shortcut))", modifiers: []) { app.panel.show() })
        menu.addItem(ActionItem("Nueva idea", modifiers: []) { app.newIdea() })
        menu.addItem(.separator())
        menu.addItem(ActionItem("Abrir carpeta de notas", modifiers: []) { app.openDataFolder() })
        menu.addItem(ActionItem("Ajustes…", modifiers: []) { app.showSettings() })
        menu.addItem(.separator())
        menu.addItem(ActionItem("Salir de Nexo", modifiers: []) { NSApp.terminate(nil) })
        item.menu = menu
        item.button?.performClick(nil)
        item.menu = nil
    }

    /// Dos tarjetas unidas por una flecha, como imagen plantilla.
    private static func icon() -> NSImage {
        let image = NSImage(size: NSSize(width: 18, height: 18), flipped: true) { _ in
            NSColor.black.setStroke()
            NSColor.black.setFill()
            let a = NSBezierPath(roundedRect: NSRect(x: 1.5, y: 2.5, width: 8, height: 5.5), xRadius: 1.6, yRadius: 1.6)
            a.lineWidth = 1.5
            a.stroke()
            let b = NSBezierPath(roundedRect: NSRect(x: 8.5, y: 10, width: 8, height: 5.5), xRadius: 1.6, yRadius: 1.6)
            b.lineWidth = 1.5
            b.stroke()
            let link = NSBezierPath()
            link.move(to: NSPoint(x: 4.5, y: 8))
            link.curve(to: NSPoint(x: 7.6, y: 12.75), controlPoint1: NSPoint(x: 4.5, y: 11.5),
                       controlPoint2: NSPoint(x: 5.5, y: 12.75))
            link.lineWidth = 1.4
            link.stroke()
            let head = NSBezierPath()
            head.move(to: NSPoint(x: 8.6, y: 12.75))
            head.line(to: NSPoint(x: 6.2, y: 10.9))
            head.line(to: NSPoint(x: 6.2, y: 14.6))
            head.close()
            head.fill()
            return true
        }
        image.isTemplate = true
        return image
    }
}
