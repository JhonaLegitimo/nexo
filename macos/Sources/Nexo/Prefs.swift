import AppKit
import Carbon.HIToolbox

/// Esquina de la pantalla que abre Nexo.
enum HotCornerPosition: Int, CaseIterable {
    case none = 0, topLeft, topRight, bottomLeft, bottomRight

    var title: String {
        switch self {
        case .none: return "Ninguna"
        case .topLeft: return "Arriba a la izquierda"
        case .topRight: return "Arriba a la derecha"
        case .bottomLeft: return "Abajo a la izquierda"
        case .bottomRight: return "Abajo a la derecha"
        }
    }

    /// Clave de la esquina activa del sistema (Dock) en la misma posición.
    private var dockKey: String? {
        switch self {
        case .none: return nil
        case .topLeft: return "wvous-tl-corner"
        case .topRight: return "wvous-tr-corner"
        case .bottomLeft: return "wvous-bl-corner"
        case .bottomRight: return "wvous-br-corner"
        }
    }

    /// Lo que hace macOS en esa misma esquina, si hace algo.
    var systemAction: String? {
        guard let key = dockKey,
              let value = UserDefaults(suiteName: "com.apple.dock")?.integer(forKey: key),
              value > 1 else { return nil }
        switch value {
        case 2: return "Mission Control"
        case 3: return "Ventanas de la app"
        case 4: return "Escritorio"
        case 5: return "Iniciar protector de pantalla"
        case 6: return "Desactivar protector de pantalla"
        case 10: return "Poner la pantalla en reposo"
        case 11: return "Launchpad"
        case 12: return "Centro de notificaciones"
        case 13: return "Bloquear pantalla"
        case 14: return "Nota rápida"
        default: return "otra acción del sistema"
        }
    }
}

/// Atajo global en formato Carbon (código de tecla + modificadores).
struct Shortcut: Equatable {
    var keyCode: UInt32
    var modifiers: UInt32

    static let standard = Shortcut(keyCode: UInt32(kVK_ANSI_N), modifiers: UInt32(controlKey | optionKey))

    init(keyCode: UInt32, modifiers: UInt32) {
        self.keyCode = keyCode
        self.modifiers = modifiers
    }

    /// Solo acepta combinaciones con ⌘ o ⌃: macOS rechaza las de solo ⌥/⇧.
    init?(event: NSEvent) {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        var mods: UInt32 = 0
        if flags.contains(.command) { mods |= UInt32(cmdKey) }
        if flags.contains(.option) { mods |= UInt32(optionKey) }
        if flags.contains(.control) { mods |= UInt32(controlKey) }
        if flags.contains(.shift) { mods |= UInt32(shiftKey) }
        guard mods & UInt32(cmdKey | controlKey) != 0 else { return nil }
        let modifierKeys = [kVK_Command, kVK_RightCommand, kVK_Shift, kVK_RightShift, kVK_Option,
                            kVK_RightOption, kVK_Control, kVK_RightControl, kVK_CapsLock, kVK_Function]
        guard !modifierKeys.contains(Int(event.keyCode)) else { return nil }
        self.init(keyCode: UInt32(event.keyCode), modifiers: mods)
    }

    var display: String {
        var s = ""
        if modifiers & UInt32(controlKey) != 0 { s += "⌃" }
        if modifiers & UInt32(optionKey) != 0 { s += "⌥" }
        if modifiers & UInt32(shiftKey) != 0 { s += "⇧" }
        if modifiers & UInt32(cmdKey) != 0 { s += "⌘" }
        return s + Shortcut.keyName(keyCode)
    }

    static func keyName(_ code: UInt32) -> String {
        let special: [Int: String] = [
            kVK_Space: "Espacio", kVK_Return: "↩", kVK_Tab: "⇥", kVK_Delete: "⌫",
            kVK_ForwardDelete: "⌦", kVK_Escape: "⎋", kVK_LeftArrow: "←", kVK_RightArrow: "→",
            kVK_UpArrow: "↑", kVK_DownArrow: "↓", kVK_Home: "↖", kVK_End: "↘",
            kVK_PageUp: "⇞", kVK_PageDown: "⇟",
            kVK_F1: "F1", kVK_F2: "F2", kVK_F3: "F3", kVK_F4: "F4", kVK_F5: "F5", kVK_F6: "F6",
            kVK_F7: "F7", kVK_F8: "F8", kVK_F9: "F9", kVK_F10: "F10", kVK_F11: "F11", kVK_F12: "F12",
        ]
        if let name = special[Int(code)] { return name }
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
              let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else {
            return "#\(code)"
        }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        var deadKeys: UInt32 = 0
        var length = 0
        let maxLength = 4
        var chars = [UniChar](repeating: 0, count: maxLength)
        let status = data.withUnsafeBytes { buffer -> OSStatus in
            guard let base = buffer.baseAddress else { return -1 }
            return UCKeyTranslate(base.assumingMemoryBound(to: UCKeyboardLayout.self), UInt16(code),
                                  UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
                                  OptionBits(1 << kUCKeyTranslateNoDeadKeysBit), &deadKeys,
                                  maxLength, &length, &chars)
        }
        guard status == noErr, length > 0 else { return "#\(code)" }
        return String(utf16CodeUnits: chars, count: length).uppercased()
    }
}

/// Preferencias guardadas en UserDefaults.
final class Prefs {
    static let shared = Prefs()
    private let d = UserDefaults.standard

    static var defaultDataDir: String {
        (NSHomeDirectory() as NSString).appendingPathComponent("Nexo")
    }

    var dataDir: String {
        get { d.string(forKey: "dataDir") ?? Prefs.defaultDataDir }
        set { d.set(newValue, forKey: "dataDir") }
    }

    var shortcut: Shortcut {
        get {
            guard d.object(forKey: "hotKeyCode") != nil else { return .standard }
            return Shortcut(keyCode: UInt32(d.integer(forKey: "hotKeyCode")),
                            modifiers: UInt32(d.integer(forKey: "hotKeyMods")))
        }
        set {
            d.set(Int(newValue.keyCode), forKey: "hotKeyCode")
            d.set(Int(newValue.modifiers), forKey: "hotKeyMods")
        }
    }

    var hotCorner: HotCornerPosition {
        get {
            guard d.object(forKey: "hotCorner") != nil else { return .bottomRight }
            return HotCornerPosition(rawValue: d.integer(forKey: "hotCorner")) ?? .none
        }
        set { d.set(newValue.rawValue, forKey: "hotCorner") }
    }

    var alwaysOnTop: Bool {
        get { d.object(forKey: "alwaysOnTop") as? Bool ?? true }
        set { d.set(newValue, forKey: "alwaysOnTop") }
    }

    var sidebarVisible: Bool {
        get { d.object(forKey: "sidebarVisible") as? Bool ?? true }
        set { d.set(newValue, forKey: "sidebarVisible") }
    }

    var lastBoard: String? {
        get { d.string(forKey: "lastBoard") }
        set { d.set(newValue, forKey: "lastBoard") }
    }

    var panelFrame: NSRect? {
        get { d.string(forKey: "panelFrame").map(NSRectFromString) }
        set { d.set(newValue.map(NSStringFromRect), forKey: "panelFrame") }
    }

    var launchedBefore: Bool {
        get { d.bool(forKey: "launchedBefore") }
        set { d.set(newValue, forKey: "launchedBefore") }
    }

    func viewport(for board: String) -> (origin: CGPoint, scale: CGFloat)? {
        guard let all = d.dictionary(forKey: "viewports") as? [String: [Double]],
              let v = all[board], v.count == 3 else { return nil }
        return (CGPoint(x: v[0], y: v[1]), CGFloat(v[2]))
    }

    func setViewport(_ origin: CGPoint, _ scale: CGFloat, for board: String) {
        var all = d.dictionary(forKey: "viewports") as? [String: [Double]] ?? [:]
        all[board] = [Double(origin.x), Double(origin.y), Double(scale)]
        if all.count > 300 {
            for key in all.keys.prefix(all.count - 300) where key != board {
                all[key] = nil
            }
        }
        d.set(all, forKey: "viewports")
    }

    func moveViewport(from old: String, to new: String) {
        guard var all = d.dictionary(forKey: "viewports") as? [String: [Double]], let v = all[old] else { return }
        all[old] = nil
        all[new] = v
        d.set(all, forKey: "viewports")
    }
}
