import AppKit

// Nexo vive en la barra de menús (LSUIElement en Info.plist): sin icono en el
// Dock y sin activarse al abrir el panel, para no cambiar de escritorio.
let app = NSApplication.shared
let appDelegate = AppDelegate()
app.delegate = appDelegate
if Bundle.main.object(forInfoDictionaryKey: "LSUIElement") == nil {
    // Ejecutado fuera del .app (swift run): mismo comportamiento.
    app.setActivationPolicy(.accessory)
}
withExtendedLifetime(appDelegate) {
    app.run()
}
