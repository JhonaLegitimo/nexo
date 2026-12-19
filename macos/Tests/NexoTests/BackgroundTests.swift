import Foundation
import Testing
@testable import Nexo

@Test @MainActor func onlyLatestSearchDisplaysPendingEdits() async throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let bridge = try CoreBridge(dataDir: directory.path)
    _ = try bridge.core.apply(board: "Bandeja", op: .pasteList(
        text: "- Datos anteriores\n- Acción nueva", x: 0, y: 0), group: nil)
    bridge.search("datos", immediately: true) { _ in Issue.record("Consulta obsoleta") }
    bridge.search("acción") { _ in Issue.record("Consulta sustituida") }
    let hits: [SearchHit] = await withCheckedContinuation { continuation in
        bridge.search("accion nueva") { result in
            #expect(Thread.isMainThread)
            continuation.resume(returning: result)
        }
    }
    #expect(hits.map(\.snippet) == ["Acción nueva"])
    #expect(bridge.core.hasUnsaved())
}

@Test @MainActor func switchingFoldersWaitsForTheLastEdit() throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let bridge = try CoreBridge(dataDir: directory.path)
    let delta = try bridge.core.apply(board: "Bandeja", op: .pasteList(text: "Inicial", x: 0, y: 0), group: nil)
    let id = try #require(delta.created.first)
    bridge.saveInBackground()
    _ = try bridge.core.apply(board: "Bandeja", op: .setText(id: id, text: "Final"), group: nil)
    bridge.scheduleSave()
    try bridge.switchFolder(to: directory.appendingPathComponent("Otra").path)
    let disk = try NexoCore(dataDir: directory.path).openBoard(board: "Bandeja")
    #expect(disk.cards.first?.text == "Final")
    let other = try bridge.core.openBoard(board: "Bandeja")
    #expect(other.cards.isEmpty)
}
