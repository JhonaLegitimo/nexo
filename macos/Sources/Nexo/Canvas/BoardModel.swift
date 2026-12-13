import Foundation

/// Copia del tablero en la interfaz, actualizada con los `BoardDelta` del núcleo.
final class BoardModel {
    var id: String
    var title: String
    private(set) var cards: [String: Card] = [:]
    /// De abajo arriba.
    private(set) var order: [String] = []
    private(set) var arrows: [String: Arrow] = [:]
    private(set) var arrowOrder: [String] = []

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
        for card in delta.cards {
            if cards[card.id] == nil && delta.order == nil {
                order.append(card.id)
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
            if arrows[arrow.id] == nil {
                arrowOrder.append(arrow.id)
            }
            arrows[arrow.id] = arrow
        }
        if !delta.removedArrows.isEmpty {
            for id in delta.removedArrows {
                arrows[id] = nil
            }
            arrowOrder.removeAll { arrows[$0] == nil }
        }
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
