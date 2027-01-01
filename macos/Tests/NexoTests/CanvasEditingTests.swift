import AppKit
import Testing
@testable import Nexo

@Test @MainActor func editingLongCardKeepsClickedLineInView() throws {
    _ = NSApplication.shared
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let bridge = try CoreBridge(dataDir: directory.path)
    let canvas = CanvasView(bridge: bridge)
    defer {
        canvas.endEditing()
        bridge.flushNow()
    }
    canvas.setFrameSize(NSSize(width: 540, height: 320))
    canvas.load(try bridge.core.openBoard(board: "Bandeja"), viewport: (origin: .zero, scale: 1.5))
    let prefix = String(repeating: "Texto 📝\n", count: 260)
    let suffix = "Aquí\n" + String(repeating: "Otra línea\n", count: 100)
    let text = prefix + suffix
    let id = try #require(canvas.perform(.addCard(x: 40, y: 80, width: 260, height: 40,
                                                 text: text, color: nil))?.created.first)
    let card = try #require(canvas.model?.cards[id])
    let para = canvas.layout(for: card).paras[260]
    let click = CGPoint(x: card.x + CardStyle.padX, y: card.y + CardStyle.padY + para.y + para.height / 2)
    canvas.center(on: CGPoint(x: card.x + card.width / 2, y: click.y))
    let origin = canvas.origin
    let event = try #require(NSEvent.mouseEvent(with: .leftMouseDown,
        location: canvas.convert(canvas.toView(click), to: nil), modifierFlags: [], timestamp: 0,
        windowNumber: 0, context: nil, eventNumber: 1, clickCount: 2, pressure: 1))
    canvas.mouseDown(with: event)
    let editor = try #require(canvas.editorHost?.textView)
    #expect(editor.selectedRange() == NSRange(location: prefix.utf16.count, length: 0))
    #expect(canvas.origin == origin)
    editor.insertText("X", replacementRange: editor.selectedRange())
    #expect(canvas.model?.cards[id]?.text == prefix + "X" + suffix)
    #expect(canvas.origin == origin)
    editor.deleteBackward(nil)
    #expect(canvas.model?.cards[id]?.text == text)
    #expect(canvas.origin == origin)

    // Una línea nueva fuera del encuadre sí debe desplazar la vista.
    editor.setSelectedRange(NSRange(location: text.utf16.count, length: 0))
    editor.insertText("\n", replacementRange: editor.selectedRange())
    let rect = try #require(canvas.model?.rect(id))
    #expect(canvas.visibleWorld.maxY >= rect.maxY - CardStyle.padY)
    #expect(canvas.origin.x == origin.x)

    // Un único párrafo también puede ocupar muchas pantallas.
    canvas.endEditing()
    let wrapped = String(repeating: "Una idea larga con espacios ", count: 180)
    canvas.perform(.setText(id: id, text: wrapped))
    let middle = try #require(canvas.model?.rect(id)).center
    canvas.center(on: middle)
    let wrappedOrigin = canvas.origin
    canvas.beginEditing(id, at: middle)
    let position = editor.selectedRange().location
    #expect(position > wrapped.utf16.count / 3)
    #expect(position < wrapped.utf16.count * 2 / 3)
    editor.insertText("X", replacementRange: editor.selectedRange())
    #expect(canvas.origin == wrappedOrigin)
}
