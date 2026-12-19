import AppKit

/// Copia del tablero en la interfaz, actualizada con los `BoardDelta` del núcleo.
final class BoardModel {
    var id: String
    var title: String
    private(set) var cards: [String: Card] = [:]
    /// De abajo arriba.
    private(set) var order: [String] = []
    private(set) var arrows: [String: Arrow] = [:]
    private(set) var arrowOrder: [String] = []

    private var labelSizes: [String: CGSize] = [:]
    private var spatial: SpatialIndex?

    private var index: SpatialIndex? {
        guard order.count + arrowOrder.count >= 256 else { return nil }
        if spatial == nil { spatial = SpatialIndex(self) }
        return spatial
    }

    func cardIDs(in area: CGRect) -> [String] {
        index?.cardIDs(in: area, order: order) ?? order
    }

    func arrowIDs(in area: CGRect) -> [String] {
        index?.arrowIDs(in: area, order: arrowOrder) ?? arrowOrder
    }

    func labelRect(for arrow: Arrow, on curve: ArrowCurve) -> CGRect? {
        guard let label = arrow.label, !label.isEmpty else { return nil }
        let size: CGSize
        if let cached = labelSizes[arrow.id] {
            size = cached
        } else {
            size = NSAttributedString(string: label, attributes: [.font: Self.labelFont]).size()
            labelSizes[arrow.id] = size
        }
        let mid = curve.point(0.5)
        return CGRect(x: mid.x - size.width / 2 - 7, y: mid.y - size.height / 2 - 3,
                      width: size.width + 14, height: size.height + 6)
    }

    static let labelFont = NSFont.systemFont(ofSize: 12, weight: .medium)

    init(_ snapshot: BoardSnapshot) {
        id = snapshot.info.id
        title = snapshot.info.title
        for card in snapshot.cards {
            cards[card.id] = card
            order.append(card.id)
        }
        for arrow in snapshot.arrows {
            arrows[arrow.id] = arrow
            arrowOrder.append(arrow.id)
        }
    }

    func apply(_ delta: BoardDelta) {
        if delta.order != nil || delta.arrowOrder != nil ||
            !delta.removedCards.isEmpty || !delta.removedArrows.isEmpty {
            spatial = nil
        }
        var moved: [String] = []
        for card in delta.cards {
            if let old = cards[card.id] {
                if spatial != nil && (old.x != card.x || old.y != card.y ||
                                      old.width != card.width || old.height != card.height) {
                    moved.append(card.id)
                }
            } else {
                spatial = nil
                if delta.order == nil { order.append(card.id) }
            }
            cards[card.id] = card
        }
        for id in delta.removedCards {
            cards[id] = nil
        }
        if let newOrder = delta.order {
            order = newOrder.filter { cards[$0] != nil }
        } else if !delta.removedCards.isEmpty {
            order.removeAll { cards[$0] == nil }
        }
        for arrow in delta.arrows {
            if let old = arrows[arrow.id] {
                if old.from != arrow.from || old.to != arrow.to { spatial = nil }
                if old.label != arrow.label { labelSizes[arrow.id] = nil }
            } else {
                spatial = nil
                if delta.arrowOrder == nil { arrowOrder.append(arrow.id) }
            }
            arrows[arrow.id] = arrow
        }
        for id in delta.removedArrows {
            labelSizes[id] = nil
            arrows[id] = nil
        }
        if let newOrder = delta.arrowOrder {
            arrowOrder = newOrder.filter { arrows[$0] != nil }
        } else if !delta.removedArrows.isEmpty {
            arrowOrder.removeAll { arrows[$0] == nil }
        }
        spatial?.update(self, moved: moved, changed: delta.arrows)
    }

    func rect(_ id: String) -> CGRect? {
        cards[id].map { CGRect(x: $0.x, y: $0.y, width: $0.width, height: $0.height) }
    }

    /// Rectángulo que contiene todas las tarjetas.
    var bounds: CGRect? {
        var result: CGRect?
        for card in cards.values {
            let r = CGRect(x: card.x, y: card.y, width: card.width, height: card.height)
            result = result?.union(r) ?? r
        }
        return result
    }

    func bounds(of ids: [String]) -> CGRect? {
        var result: CGRect?
        for id in ids {
            if let r = rect(id) {
                result = result?.union(r) ?? r
            }
        }
        return result
    }
}
