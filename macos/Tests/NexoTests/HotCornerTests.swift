import AppKit
import QuartzCore
import Testing
@testable import Nexo

@Test @MainActor func idleCyclesReuseTheMouseMonitors() throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let panel = PanelController(bridge: try CoreBridge(dataDir: directory.path))
    var installations = 0
    var removals = 0
    var samples = 0
    var move: (() -> Void)?
    var corner: HotCorner? = HotCorner(position: .bottomRight, panel: panel, observeMovement: { moved in
        installations += 1
        move = moved
        return { removals += 1 }
    }, location: {
        samples += 1
        return CGPoint(x: 320, y: 240)
    })

    for _ in 0..<1_000 {
        move?()
        move?() // Mientras el temporizador funciona, el evento no vuelve a consultar la posición.
        corner?.sample(at: CACurrentMediaTime() + 1)
    }
    #expect(samples == 2_000)
    corner?.position = .topLeft
    #expect(installations == 1)
    #expect(removals == 0)

    corner?.position = .none
    move?() // Un último aviso en tránsito tampoco debe reactivar el temporizador.
    #expect(samples == 2_000)
    #expect(removals == 1)
    corner?.position = .bottomLeft
    #expect(installations == 2)
    move?()
    #expect(samples == 2_001)
    corner = nil
    #expect(removals == 2)
}

@Test func openingRequiresOneAndAHalfSecondsInOneCorner() {
    var gesture = CornerGesture()
    #expect(gesture.update(screen: 0, visible: false, now: 0) == .none)
    #expect(gesture.update(screen: 0, visible: false, now: 0.19) == .none)
    #expect(gesture.update(screen: 0, visible: false, now: 0.25) == .preview(remaining: 1.25))
    #expect(gesture.update(screen: 0, visible: false, now: 1.49) == .none)
    #expect(gesture.update(screen: 0, visible: false, now: 1.5) == .open)
    #expect(gesture.update(screen: 0, visible: true, now: 10) == .none)
    #expect(gesture.update(screen: nil, visible: true, now: 11) == .none)
    #expect(gesture.update(screen: 0, visible: true, now: 12) == .none)
    #expect(gesture.update(screen: 0, visible: true, now: 12.14) == .none)
    #expect(gesture.update(screen: 0, visible: true, now: 12.16) == .close)
    #expect(gesture.update(screen: 0, visible: false, now: 20) == .none)
}

@Test func leavingOrChangingScreensCancelsThePreview() {
    var gesture = CornerGesture()
    _ = gesture.update(screen: 0, visible: false, now: 0)
    _ = gesture.update(screen: 0, visible: false, now: 1)
    #expect(gesture.update(screen: nil, visible: false, now: 1.4) == .cancel)
    #expect(!gesture.isHolding)
    _ = gesture.update(screen: 0, visible: false, now: 2)
    _ = gesture.update(screen: 0, visible: false, now: 2.5)
    #expect(gesture.update(screen: 1, visible: false, now: 3.25) == .cancel)
    #expect(gesture.update(screen: 1, visible: false, now: 3.375) == .none)
    #expect(gesture.update(screen: 1, visible: false, now: 3.5) == .preview(remaining: 1.25))
    #expect(gesture.update(screen: 1, visible: false, now: 4.74) == .none)
    #expect(gesture.update(screen: 1, visible: false, now: 4.75) == .open)
}

@Test func shortcutDuringPreviewNeverClosesThePanel() {
    var gesture = CornerGesture()
    _ = gesture.update(screen: 0, visible: false, now: 0)
    _ = gesture.update(screen: 0, visible: false, now: 0.5)
    #expect(gesture.update(screen: 0, visible: true, now: 0.7) == .cancel)
    #expect(gesture.update(screen: 0, visible: true, now: 3) == .none)
}

@Test func fourCornersOnSecondaryDisplay() {
    let screen = CGRect(x: -1440, y: 10, width: 1440, height: 900)
    let corners: [(HotCornerPosition, CGPoint)] = [
        (.topLeft, CGPoint(x: -1440, y: 910)), (.topRight, CGPoint(x: -1, y: 910)),
        (.bottomLeft, CGPoint(x: -1439, y: 11)), (.bottomRight, CGPoint(x: -1, y: 11)),
    ]
    for (corner, point) in corners {
        for position in HotCornerPosition.allCases {
            #expect(position.contains(point, in: screen) == (position == corner))
        }
        #expect(!corner.contains(screen.center, in: screen))
        #expect(!corner.contains(CGPoint(x: 0, y: 0), in: screen))
    }
}
