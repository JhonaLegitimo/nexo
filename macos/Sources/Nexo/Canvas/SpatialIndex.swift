import Foundation

/// Cuadrícula en coordenadas del tablero. Los números de cada celda son
/// posiciones en order / arrowOrder para respetar el apilamiento al dibujar.
private struct SpatialGrid {
    private struct Cell: Hashable {
        let x, y: Int
    }

    private struct Span: Equatable {
        let xs, ys: ClosedRange<Int>

        init?(_ rect: CGRect, limit: Int) {
            let size: CGFloat = 384
            guard !rect.isNull, rect.minX >= -1e12, rect.maxX <= 1e12,
                  rect.minY >= -1e12, rect.maxY <= 1e12 else { return nil }
            xs = Int(floor(rect.minX / size))...Int(floor(rect.maxX / size))
            ys = Int(floor(rect.minY / size))...Int(floor(rect.maxY / size))
            guard xs.count <= limit, ys.count <= limit / xs.count else { return nil }
        }

        func visit(_ body: (Cell) -> Void) {
            for x in xs {
                for y in ys { body(Cell(x: x, y: y)) }
            }
        }
    }

    private var cells: [Cell: Set<Int>] = [:]
    private var spans: [Span?] = []
    // Una flecha muy larga o un grupo enorme no debe crear miles de celdas.
    private var large = Set<Int>()

    mutating func put(_ slot: Int, _ bounds: CGRect) {
        let next = Span(bounds, limit: 64)
        if slot == spans.count {
            spans.append(next)
        } else {
            guard spans[slot] != next else { return }
            if let old = spans[slot] {
                old.visit { cell in
                    cells[cell]?.remove(slot)
                    if cells[cell]?.isEmpty == true { cells[cell] = nil }
                }
            } else {
                large.remove(slot)
            }
            spans[slot] = next
        }
        if let next {
            next.visit { cells[$0, default: []].insert(slot) }
        } else {
            large.insert(slot)
        }
    }

    func candidates(in rect: CGRect, order: [String]) -> [String] {
        guard let area = Span(rect, limit: 512) else { return order }
        var found = large
        area.visit { cell in
            if let slots = cells[cell] { found.formUnion(slots) }
        }
        if found.count * 2 >= order.count { return order }
        return found.sorted().map { order[$0] }
    }
}

/// Se reconstruye si cambia el orden. Durante un arrastre se actualizan
/// únicamente las tarjetas desplazadas y sus flechas incidentes.
final class SpatialIndex {
    private var cards = SpatialGrid()
    private var arrows = SpatialGrid()
    private var cardSlots: [String: Int] = [:]
    private var arrowSlots: [String: Int] = [:]
    private var incident: [String: [Int]] = [:]

    init(_ board: BoardModel) {
        for (slot, id) in board.order.enumerated() {
            cardSlots[id] = slot
            cards.put(slot, board.rect(id) ?? .null)
        }
        for (slot, id) in board.arrowOrder.enumerated() {
            arrowSlots[id] = slot
            if let arrow = board.arrows[id] {
                incident[arrow.from, default: []].append(slot)
                incident[arrow.to, default: []].append(slot)
            }
            arrows.put(slot, bounds(of: id, in: board))
        }
    }

    private func bounds(of id: String, in board: BoardModel) -> CGRect {
        guard let arrow = board.arrows[id], let a = board.rect(arrow.from),
              let b = board.rect(arrow.to) else { return .null }
        let curve = ArrowCurve(from: a, arrow.fromSide, to: b, arrow.toSide)
        let bounds = curve.bounds.insetBy(dx: -20, dy: -20)
        if let label = board.labelRect(for: arrow, on: curve) { return bounds.union(label) }
        return bounds
    }

    func update(_ board: BoardModel, moved: [String], changed: [Arrow]) {
        var affected = Set<Int>()
        for id in moved {
            if let slot = cardSlots[id], let rect = board.rect(id) { cards.put(slot, rect) }
            if let adjacent = incident[id] { affected.formUnion(adjacent) }
        }
        for arrow in changed {
            if let slot = arrowSlots[arrow.id] { affected.insert(slot) }
        }
        for slot in affected {
            arrows.put(slot, bounds(of: board.arrowOrder[slot], in: board))
        }
    }

    func cardIDs(in area: CGRect, order: [String]) -> [String] {
        cards.candidates(in: area, order: order)
    }

    func arrowIDs(in area: CGRect, order: [String]) -> [String] {
        arrows.candidates(in: area, order: order)
    }
}
