import AppKit

/// Curva Bézier de una flecha entre dos lados de tarjeta.
struct ArrowCurve {
    let p0: CGPoint
    let c1: CGPoint
    let c2: CGPoint
    let p3: CGPoint

    static func anchor(_ r: CGRect, _ side: Side) -> CGPoint {
        switch side {
        case .top: return CGPoint(x: r.midX, y: r.minY)
        case .right: return CGPoint(x: r.maxX, y: r.midY)
        case .bottom: return CGPoint(x: r.midX, y: r.maxY)
        case .left: return CGPoint(x: r.minX, y: r.midY)
        }
    }

    static func normal(_ side: Side) -> CGVector {
        switch side {
        case .top: return CGVector(dx: 0, dy: -1)
        case .right: return CGVector(dx: 1, dy: 0)
        case .bottom: return CGVector(dx: 0, dy: 1)
        case .left: return CGVector(dx: -1, dy: 0)
        }
    }

    /// Igual que el núcleo: prefiere conexiones horizontales.
    static func bestSides(_ a: CGRect, _ b: CGRect) -> (Side, Side) {
        let dx = b.midX - a.midX
        let dy = b.midY - a.midY
        let apartX = b.minX >= a.maxX || a.minX >= b.maxX
        let apartY = b.minY >= a.maxY || a.minY >= b.maxY
        let horizontal: Bool
        if apartX && !apartY {
            horizontal = true
        } else if apartY && !apartX {
            horizontal = false
        } else if apartX && apartY {
            horizontal = abs(dx) >= 0.6 * abs(dy)
        } else {
            horizontal = abs(dx) >= abs(dy)
        }
        if horizontal {
            return dx >= 0 ? (.right, .left) : (.left, .right)
        }
        return dy >= 0 ? (.bottom, .top) : (.top, .bottom)
    }

    init(from a: CGRect, _ fromSide: Side, to b: CGRect, _ toSide: Side) {
        p0 = ArrowCurve.anchor(a, fromSide)
        p3 = ArrowCurve.anchor(b, toSide)
        let d = ArrowCurve.reach(p0, p3)
        let n0 = ArrowCurve.normal(fromSide)
        let n3 = ArrowCurve.normal(toSide)
        c1 = CGPoint(x: p0.x + n0.dx * d, y: p0.y + n0.dy * d)
        c2 = CGPoint(x: p3.x + n3.dx * d, y: p3.y + n3.dy * d)
    }

    /// Borrador mientras se arrastra desde un asa hasta un punto libre.
    init(from a: CGRect, _ fromSide: Side, toPoint p: CGPoint) {
        p0 = ArrowCurve.anchor(a, fromSide)
        p3 = p
        let d = ArrowCurve.reach(p0, p3)
        let n0 = ArrowCurve.normal(fromSide)
        c1 = CGPoint(x: p0.x + n0.dx * d, y: p0.y + n0.dy * d)
        c2 = CGPoint(x: (c1.x + p.x) / 2, y: (c1.y + p.y) / 2)
    }

    private static func reach(_ a: CGPoint, _ b: CGPoint) -> CGFloat {
        min(max(hypot(b.x - a.x, b.y - a.y) * 0.4, 24), 160)
    }

    func point(_ t: CGFloat) -> CGPoint {
        let u = 1 - t
        let a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t
        return CGPoint(x: a * p0.x + b * c1.x + c * c2.x + d * p3.x,
                       y: a * p0.y + b * c1.y + c * c2.y + d * p3.y)
    }

    /// Dirección con la que la curva llega a `p3`.
    var endDirection: CGVector {
        for from in [c2, c1, p0] {
            let v = CGVector(dx: p3.x - from.x, dy: p3.y - from.y)
            if hypot(v.dx, v.dy) > 0.5 { return v }
        }
        return CGVector(dx: 1, dy: 0)
    }

    /// Dirección con la que la curva sale de `p0` (hacia fuera de la tarjeta).
    var startDirection: CGVector {
        for to in [c1, c2, p3] {
            let v = CGVector(dx: to.x - p0.x, dy: to.y - p0.y)
            if hypot(v.dx, v.dy) > 0.5 { return v }
        }
        return CGVector(dx: 1, dy: 0)
    }

    var bounds: CGRect {
        let xs = [p0.x, c1.x, c2.x, p3.x]
        let ys = [p0.y, c1.y, c2.y, p3.y]
        let minX = xs.min() ?? 0, minY = ys.min() ?? 0
        return CGRect(x: minX, y: minY, width: (xs.max() ?? 0) - minX, height: (ys.max() ?? 0) - minY)
    }

    func distance(to p: CGPoint) -> CGFloat {
        var best = CGFloat.greatestFiniteMagnitude
        var prev = p0
        let steps = 28
        for i in 1...steps {
            let next = point(CGFloat(i) / CGFloat(steps))
            best = min(best, ArrowCurve.segmentDistance(p, prev, next))
            prev = next
        }
        return best
    }

    private static func segmentDistance(_ p: CGPoint, _ a: CGPoint, _ b: CGPoint) -> CGFloat {
        let dx = b.x - a.x, dy = b.y - a.y
        let len2 = dx * dx + dy * dy
        guard len2 > 0 else { return hypot(p.x - a.x, p.y - a.y) }
        let t = max(0, min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2))
        return hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
    }

    /// Trazo de la curva, recortado donde van las puntas.
    func strokePath(trimStart: CGFloat, trimEnd: CGFloat) -> NSBezierPath {
        let s = ArrowCurve.unit(startDirection)
        let e = ArrowCurve.unit(endDirection)
        let start = CGPoint(x: p0.x + s.dx * trimStart, y: p0.y + s.dy * trimStart)
        let end = CGPoint(x: p3.x - e.dx * trimEnd, y: p3.y - e.dy * trimEnd)
        let path = NSBezierPath()
        path.move(to: start)
        path.curve(to: end, controlPoint1: c1, controlPoint2: c2)
        return path
    }

    static func unit(_ v: CGVector) -> CGVector {
        let len = hypot(v.dx, v.dy)
        guard len > 0 else { return CGVector(dx: 1, dy: 0) }
        return CGVector(dx: v.dx / len, dy: v.dy / len)
    }

    /// Punta triangular con el vértice en `tip`, apuntando en `direction`.
    static func head(tip: CGPoint, direction: CGVector, size: CGFloat) -> NSBezierPath {
        let u = unit(direction)
        let base = CGPoint(x: tip.x - u.dx * size, y: tip.y - u.dy * size)
        let half = size * 0.5
        let path = NSBezierPath()
        path.move(to: tip)
        path.line(to: CGPoint(x: base.x - u.dy * half, y: base.y + u.dx * half))
        path.line(to: CGPoint(x: base.x + u.dy * half, y: base.y - u.dx * half))
        path.close()
        return path
    }
}
