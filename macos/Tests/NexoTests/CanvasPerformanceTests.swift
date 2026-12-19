import AppKit
import Testing
@testable import Nexo

@Test @MainActor func movementDoesNotRebuildEvictedLayouts() throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let bridge = try CoreBridge(dataDir: directory.path)
    let board = "Bandeja"
    let ids = try bridge.core.apply(board: board, op: .pasteList(
        text: String(repeating: "- Una idea\n", count: 300), x: 0, y: 0), group: nil).created
    let canvas = CanvasView(bridge: bridge)
    canvas.load(try bridge.core.openBoard(board: board), viewport: nil)
    let id = try #require(ids.first)
    let initial = try #require(canvas.model?.cards[id])
    canvas.perform(.move(ids: ids, dx: 10, dy: 20))
    #expect(canvas.layouts.isEmpty)
    #expect(canvas.model?.cards[id]?.x == initial.x + 10)
    canvas.perform(.setText(id: id, text: String(repeating: "Cambio de texto ", count: 20)))
    #expect(canvas.layouts.count == 1)
    let long = try #require(canvas.model?.cards[id])
    #expect(long.height > initial.height)
    canvas.perform(.setFrame(id: id, x: long.x, y: long.y, width: 100, height: long.height))
    #expect((canvas.model?.cards[id]?.height ?? 0) > long.height)
    let undo = try bridge.core.undo(board: board)
    canvas.absorb(try #require(undo))
    #expect(canvas.model?.cards[id]?.height == long.height)
    bridge.flushNow()
}

@Test @MainActor func spatialQueriesTrackGeometryLabelsAndStacking() throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let canvas = CanvasView(bridge: try CoreBridge(dataDir: directory.path))
    func card(_ id: String, _ x: Double, _ y: Double, width: Double = 100) -> Card {
        Card(id: id, kind: "text", x: x, y: y, width: width, height: 60, color: nil, text: id)
    }
    func link(_ id: String, _ from: String, _ to: String, label: String? = nil) -> Arrow {
        Arrow(id: id, from: from, fromSide: .right, fromEnd: .plain, to: to, toSide: .left,
              toEnd: .arrow, color: nil, label: label)
    }
    var cards = (0..<300).map { card("c\($0)", Double($0 * 500), 8000) }
    cards += [card("left", -1000, -50), card("right", 900, -50), card("top", -1000, -50),
              card("wide", -30000, 600, width: 60000)]
    var arrows = (1..<300).map { link("a\($0)", "c\($0 - 1)", "c\($0)") }
    arrows.append(link("cross", "left", "right"))
    let snapshot = BoardSnapshot(info: BoardInfo(id: "test", title: "Test", modifiedMs: 0),
                                 cards: cards, arrows: arrows)
    canvas.load(snapshot, viewport: nil)
    let model = try #require(canvas.model)
    let area = CGRect(x: -10, y: -30, width: 20, height: 20)
    #expect(model.cardIDs(in: area).count < 10)
    #expect(model.arrowIDs(in: area) == ["cross"])
    #expect(canvas.arrowHit(CGPoint(x: 0, y: -20)) == "cross")
    #expect(canvas.cardHit(CGPoint(x: 0, y: 610)) == "wide")
    let point = CGPoint(x: -950, y: -20)
    #expect(canvas.cardHit(point) == "top")
    var newOrder = model.order.filter { $0 != "left" }
    newOrder.append("left")
    model.apply(BoardDelta(cards: [], removedCards: [], arrows: [], removedArrows: [],
                           order: newOrder, arrowOrder: nil, created: []))
    #expect(canvas.cardHit(point) == "left")
    model.apply(BoardDelta(cards: [card("left", -1000, 1950), card("right", 900, 1950)],
                           removedCards: [], arrows: [], removedArrows: [],
                           order: nil, arrowOrder: nil, created: []))
    #expect(canvas.cardHit(point) == "top")
    #expect(canvas.arrowHit(CGPoint(x: 0, y: -20)) == nil)
    #expect(canvas.arrowHit(CGPoint(x: 0, y: 1980)) == "cross")
    let labeled = link("cross", "left", "right", label: String(repeating: "M", count: 380))
    model.apply(BoardDelta(cards: [], removedCards: [], arrows: [labeled], removedArrows: [],
                           order: nil, arrowOrder: nil, created: []))
    let label = try #require(canvas.labelRect(for: labeled))
    #expect(label.maxX > 1500)
    #expect(canvas.arrowHit(CGPoint(x: 1500, y: 1980)) == "cross")
    #expect(model.cardIDs(in: .infinite) == newOrder)
    canvas.animation = (["top": CGVector(dx: 0, dy: -4000)], CACurrentMediaTime(), 10000)
    #expect(canvas.cardHit(CGPoint(x: -950, y: -4020)) == "top")
}

@Test @MainActor func undoRestoresIndexedArrowOrder() throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let core = try NexoCore(dataDir: directory.path)
    let board = "Bandeja"
    _ = try core.apply(board: board, op: .pasteList(
        text: String(repeating: "Padre\n\tHijo\n", count: 100), x: 0, y: 0), group: nil)
    let model = BoardModel(try core.openBoard(board: board))
    let before = model.arrowOrder
    let removed = try #require(before.first)
    let area = CGRect(x: 0, y: 0, width: 800, height: 300)
    let candidates = model.arrowIDs(in: area)
    #expect(candidates.contains(removed))
    model.apply(try core.apply(board: board, op: .delete(ids: [removed]), group: nil))
    #expect(!model.arrowIDs(in: area).contains(removed))
    let undo = try core.undo(board: board)
    model.apply(try #require(undo))
    #expect(model.arrowOrder == before)
    #expect(model.arrowIDs(in: area) == candidates)
}

@Test @MainActor func editingRestylesChangedLinesAndKeepsHeadings() throws {
    let style = EditorStyle()
    let storage = NSTextStorage(string: "# Título 🗂️\nTexto\n## Acción final")
    storage.delegate = style
    style.apply(to: storage, wholeDocument: true)
    func range(_ text: String) -> NSRange { (storage.string as NSString).range(of: text) }
    func font(_ text: String) -> NSFont? {
        storage.attribute(.font, at: range(text).location, effectiveRange: nil) as? NSFont
    }
    #expect(font("Título") == CardStyle.headingFont(1))
    #expect(font("Texto") == CardStyle.bodyFont)
    #expect(font("Acción") == CardStyle.headingFont(2))
    let untouched = NSAttributedString.Key("test-marker")
    storage.addAttribute(untouched, value: "test", range: range("Título"))
    storage.replaceCharacters(in: range("Texto"), with: "### Texto")
    style.apply(to: storage)
    #expect(font("Texto") == CardStyle.headingFont(3))
    #expect(storage.attribute(untouched, at: range("Título").location, effectiveRange: nil) != nil)
    storage.replaceCharacters(in: range("Texto"), with: "Una\nTexto")
    style.apply(to: storage)
    #expect(font("Una") == CardStyle.headingFont(3))
    #expect(font("Texto") == CardStyle.bodyFont)
    storage.replaceCharacters(in: range("Una\n"), with: "")
    style.apply(to: storage)
    #expect(font("Texto") == CardStyle.headingFont(3))
    storage.replaceCharacters(in: range("### "), with: "")
    storage.replaceCharacters(in: range("Texto"), with: "Nin\u{303}o")
    style.apply(to: storage)
    #expect(font("Nin\u{303}o") == CardStyle.bodyFont)
    #expect(font("Acción") == CardStyle.headingFont(2))
    storage.replaceCharacters(in: NSRange(location: 0, length: storage.length), with: "")
    style.apply(to: storage)
    #expect(storage.length == 0)
}
