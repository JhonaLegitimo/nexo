import AppKit
import QuartzCore

struct EditSession {
    let cardId: String
    /// Grupo de deshacer: crear la tarjeta y escribir en ella se deshacen juntos.
    let group: String
    let isNew: Bool
}

enum CanvasDrag {
    case none
    case marquee(start: CGPoint, current: CGPoint, base: Set<String>)
    case moving(ids: [String], start: CGPoint, sent: CGVector, group: String, clicked: String, moved: Bool)
    case resizing(id: String, start: CGPoint, original: CGRect, group: String)
    case connecting(from: String, side: Side, current: CGPoint, target: String?)
    case panning(last: CGPoint)
}

/// El lienzo: una sola vista que dibuja solo lo visible (sin una capa por
/// tarjeta) y un único editor de texto que se coloca sobre la tarjeta.
final class CanvasView: NSView {
    weak var controller: PanelController?
    let bridge: CoreBridge

    private(set) var model: BoardModel?
    var origin = CGPoint(x: -40, y: -40)
    var scale: CGFloat = 1
    var needsInitialFit = false

    var selectedCards = Set<String>()
    var selectedArrows = Set<String>()
    var anchorCard: String?
    var hoverCard: String?
    var drag: CanvasDrag = .none {
        didSet {
            if case .none = drag {
                bridge.dragging = false
            } else if !bridge.dragging {
                bridge.dragging = true
            }
            updateSyncInteraction()
        }
    }
    var layouts: [String: CardLayout] = [:]
    var flashCard: String?
    var flashTimer: Timer?
    var animation: (offsets: [String: CGVector], start: CFTimeInterval, duration: CFTimeInterval)?
    var animationTimer: Timer?
    var spaceDown = false
    var tracking: NSTrackingArea?
    /// Con la barra lateral a la vista, el borde izquierdo también se desvanece.
    var fadesLeadingEdge = false {
        didSet { needsDisplay = true }
    }

    var session: EditSession? {
        didSet { updateSyncInteraction() }
    }
    var editorHost: EditorHost?
    var editorUndo = UndoManager()
    var labelField: NSTextField?
    var labelArrow: String? {
        didSet { updateSyncInteraction() }
    }

    private var holdingSync = false
    var isInteracting: Bool {
        if case .none = drag { return session != nil || labelArrow != nil }
        return true
    }

    private func updateSyncInteraction() {
        guard holdingSync != isInteracting else { return }
        holdingSync = isInteracting
        bridge.core.setEditing(editing: holdingSync)
    }

    static let minScale: CGFloat = 0.15
    static let maxScale: CGFloat = 3

    init(bridge: CoreBridge) {
        self.bridge = bridge
        super.init(frame: .zero)
        // Las flechas y tarjetas no deben pintar sobre la barra lateral.
        clipsToBounds = true
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }
    // Transparente: debajo está el fondo de la ventana (BackdropView).
    override var isOpaque: Bool { false }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    // MARK: Cargar tableros

    func load(_ snapshot: BoardSnapshot, viewport: (origin: CGPoint, scale: CGFloat)?) {
        endEditing()
        model = BoardModel(snapshot)
        layouts.removeAll()
        selectedCards.removeAll()
        selectedArrows.removeAll()
        anchorCard = nil
        hoverCard = nil
        drag = .none
        animation = nil
        if let viewport {
            origin = viewport.origin
            scale = clampScale(viewport.scale)
            needsInitialFit = false
        } else if bounds.width > 50 && bounds.height > 50 {
            zoomToFit(maxScale: 1)
        } else {
            needsInitialFit = true
        }
        needsDisplay = true
    }

    /// El mismo tablero leído otra vez de disco: se conserva la vista.
    func reload(_ snapshot: BoardSnapshot) {
        endEditing()
        model = BoardModel(snapshot)
        layouts.removeAll()
        selectedCards = selectedCards.filter { model?.cards[$0] != nil }
        selectedArrows = selectedArrows.filter { model?.arrows[$0] != nil }
        needsDisplay = true
    }

    func finishInteraction() {
        endEditing()
        endLabelEdit(commit: true)
        flashTimer?.invalidate()
        flashTimer = nil
        flashCard = nil
        animationTimer?.invalidate()
        animationTimer = nil
        animation = nil
        drag = .none
        hoverCard = nil
        spaceDown = false
        needsDisplay = true
    }

    func unload() {
        finishInteraction()
        model = nil
        layouts.removeAll()
        selectedCards.removeAll()
        selectedArrows.removeAll()
        needsDisplay = true
    }

    func renameModel(to id: String, title: String) {
        model?.id = id
        model?.title = title
    }

    // MARK: Coordenadas

    func toWorld(_ p: CGPoint) -> CGPoint {
        CGPoint(x: p.x / scale + origin.x, y: p.y / scale + origin.y)
    }

    func toView(_ p: CGPoint) -> CGPoint {
        CGPoint(x: (p.x - origin.x) * scale, y: (p.y - origin.y) * scale)
    }

    func viewRect(_ r: CGRect) -> CGRect {
        CGRect(x: (r.minX - origin.x) * scale, y: (r.minY - origin.y) * scale,
               width: r.width * scale, height: r.height * scale)
    }

    func worldRect(_ r: CGRect) -> CGRect {
        CGRect(x: r.minX / scale + origin.x, y: r.minY / scale + origin.y,
               width: r.width / scale, height: r.height / scale)
    }

    var visibleWorld: CGRect { worldRect(bounds) }

    func locate(_ event: NSEvent) -> (view: CGPoint, world: CGPoint) {
        let v = convert(event.locationInWindow, from: nil)
        return (v, toWorld(v))
    }

    /// Rectángulo en pantalla, incluida la animación de «Ordenar».
    func displayRect(_ id: String) -> CGRect {
        guard let card = model?.cards[id] else { return .null }
        return displayRect(card)
    }

    func displayRect(_ card: Card) -> CGRect {
        var r = CGRect(x: card.x, y: card.y, width: card.width, height: card.height)
        if let animation, let offset = animation.offsets[card.id] {
            let t = min(1, (CACurrentMediaTime() - animation.start) / animation.duration)
            let remaining = pow(1 - t, 3)
            r.origin.x += offset.dx * remaining
            r.origin.y += offset.dy * remaining
        }
        return r
    }

    // MARK: Zoom y desplazamiento

    func clampScale(_ s: CGFloat) -> CGFloat {
        min(max(s, CanvasView.minScale), CanvasView.maxScale)
    }

    func zoom(to newScale: CGFloat, around point: CGPoint) {
        let world = toWorld(point)
        scale = clampScale(newScale)
        origin = CGPoint(x: world.x - point.x / scale, y: world.y - point.y / scale)
        viewportChanged()
    }

    func zoomStep(in zoomIn: Bool) {
        zoom(to: scale * (zoomIn ? 1.25 : 0.8), around: bounds.center)
    }

    func zoomTo(_ s: CGFloat) {
        zoom(to: s, around: bounds.center)
    }

    func zoomToFit(maxScale: CGFloat = 1) {
        guard let content = model?.bounds, bounds.width > 50, bounds.height > 50 else {
            scale = 1
            origin = CGPoint(x: -40, y: -40)
            viewportChanged()
            return
        }
        let margin: CGFloat = 48
        let fit = min((bounds.width - 2 * margin) / max(content.width, 1),
                      (bounds.height - 2 * margin) / max(content.height, 1), maxScale)
        scale = clampScale(fit)
        origin = CGPoint(x: content.midX - bounds.width / 2 / scale, y: content.midY - bounds.height / 2 / scale)
        viewportChanged()
    }

    func center(on p: CGPoint) {
        origin = CGPoint(x: p.x - bounds.width / 2 / scale, y: p.y - bounds.height / 2 / scale)
        viewportChanged()
    }

    /// Desplaza lo mínimo para que `r` quede a la vista.
    func ensureVisible(_ r: CGRect, margin: CGFloat = 40) {
        let visible = visibleWorld.insetBy(dx: margin / scale, dy: margin / scale)
        guard visible.width > 0, visible.height > 0, !r.isNull else { return }
        var dx: CGFloat = 0
        var dy: CGFloat = 0
        if r.width > visible.width || r.minX < visible.minX {
            dx = r.minX - visible.minX
        } else if r.maxX > visible.maxX {
            dx = r.maxX - visible.maxX
        }
        if r.height > visible.height || r.minY < visible.minY {
            dy = r.minY - visible.minY
        } else if r.maxY > visible.maxY {
            dy = r.maxY - visible.maxY
        }
        if dx != 0 || dy != 0 {
            origin.x += dx
            origin.y += dy
            viewportChanged()
        }
    }

    func viewportChanged() {
        needsDisplay = true
        layoutEditor()
        layoutLabelField()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        if needsInitialFit, newSize.width > 50, newSize.height > 50 {
            needsInitialFit = false
            zoomToFit(maxScale: 1)
        }
        layoutEditor()
        layoutLabelField()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    // MARK: Cambios en el tablero

    @discardableResult
    func perform(_ op: Op, group: String? = nil) -> BoardDelta? {
        guard let model else { return nil }
        do {
            let delta = try bridge.core.apply(board: model.id, op: op, group: group)
            if case let .setText(id, _) = op, id == session?.cardId {
                // El NSTextView ya dibuja el texto. Solo cambia el lienzo
                // si cambia la altura o se desplaza la vista.
                model.apply(delta)
                bridge.scheduleSave()
            } else {
                absorb(delta)
            }
            return delta
        } catch {
            controller?.showBanner(error.nexoMessage)
            return nil
        }
    }

    func absorb(_ delta: BoardDelta) {
        guard let model else { return }
        // Mover, ordenar y cambiar de color conservan el texto. No reconstruyas
        // maquetas expulsadas de la caché en cada evento de arrastre.
        let toFit = delta.cards.compactMap { card -> String? in
            guard card.kind == "text" else { return nil }
            guard let old = model.cards[card.id], old.kind == card.kind,
                  old.width == card.width, old.text == card.text else { return card.id }
            // Una tarjeta importada puede traer otra altura. Si ya se dibujó,
            // aprovecha la medida disponible sin maquetar las que no se ven.
            if let layout = layouts[card.id], abs(layout.fitHeight - card.height) >= 1 { return card.id }
            return nil
        }
        model.apply(delta)
        for id in delta.removedCards {
            layouts[id] = nil
        }
        if !delta.removedCards.isEmpty || !delta.removedArrows.isEmpty {
            selectedCards = selectedCards.filter { model.cards[$0] != nil }
            selectedArrows = selectedArrows.filter { model.arrows[$0] != nil }
            if let hover = hoverCard, model.cards[hover] == nil {
                hoverCard = nil
            }
        }
        fitHeights(toFit)
        bridge.scheduleSave()
        needsDisplay = true
    }

    /// La altura de cada tarjeta sigue a su texto (sin crear pasos de deshacer).
    func fitHeights(_ ids: [String]) {
        guard let model, !ids.isEmpty else { return }
        var fits: [HeightFit] = []
        for id in ids where id != session?.cardId {
            guard let card = model.cards[id], card.kind == "text" else { continue }
            let height = layout(for: card).fitHeight
            if abs(height - card.height) >= 1 {
                fits.append(HeightFit(id: id, height: height))
            }
        }
        guard !fits.isEmpty else { return }
        if let delta = try? bridge.core.fitHeights(board: model.id, fits: fits) {
            model.apply(delta)
        }
    }

    func layout(for card: Card) -> CardLayout {
        if let cached = layouts[card.id], cached.text == card.text, cached.cardWidth == card.width, cached.kind == card.kind {
            return cached
        }
        let fresh = CardLayout(text: card.text, cardWidth: card.width, kind: card.kind)
        layouts[card.id] = fresh
        return fresh
    }

    // MARK: Dibujo

    override func draw(_ dirtyRect: NSRect) {
        // Desde macOS 14 el dirtyRect puede ser mayor que la vista.
        let dirty = dirtyRect.intersection(bounds)
        guard !dirty.isEmpty else { return }
        defer { fadeEdges(dirty) }
        let dark = isDarkMode
        drawGrid(dirty, dark: dark)
        guard let model, let ctx = NSGraphicsContext.current?.cgContext else { return }

        let margin = max(40, 8 / scale)
        let visible = worldRect(dirty).insetBy(dx: -margin, dy: -margin)
        // Durante la animación la geometría en pantalla difiere del destino.
        let cardIDs = animation == nil ? model.cardIDs(in: visible) : model.order
        let arrowIDs = animation == nil ? model.arrowIDs(in: visible) : model.arrowOrder
        ctx.saveGState()
        ctx.scaleBy(x: scale, y: scale)
        ctx.translateBy(x: -origin.x, y: -origin.y)

        for id in cardIDs {
            guard let card = model.cards[id], card.kind == "group" else { continue }
            let r = displayRect(card)
            if r.intersects(visible) {
                drawGroup(card, r, dark: dark)
            }
        }
        for id in arrowIDs {
            if let arrow = model.arrows[id] {
                drawArrow(arrow, visible: visible, dark: dark)
            }
        }
        drawConnectionDraft(dark: dark)
        var drawn = 0
        for id in cardIDs {
            guard let card = model.cards[id], card.kind != "group" else { continue }
            let r = displayRect(card)
            if r.intersects(visible) {
                drawCard(card, r, dark: dark)
                drawn += 1
            }
        }
        // Al recorrer un tablero grande, limpia por lotes las maquetas
        // que salieron de la vista, sin descartar las que se siguen dibujando.
        if dirty == bounds, layouts.count > max(256, drawn * 2) {
            layouts = layouts.filter { displayRect($0.key).intersects(visible) }
        }
        for id in arrowIDs {
            if let arrow = model.arrows[id] {
                drawLabel(arrow, visible: visible, dark: dark)
            }
        }
        drawHandles(dark: dark)
        ctx.restoreGState()

        if case let .marquee(start, current, _) = drag {
            let r = viewRect(CGRect(corner: start, current))
            NSColor.controlAccentColor.withAlphaComponent(0.1).setFill()
            r.fill()
            NSColor.controlAccentColor.withAlphaComponent(0.7).setStroke()
            let path = NSBezierPath(rect: r.insetBy(dx: 0.5, dy: 0.5))
            path.lineWidth = 1
            path.stroke()
        }
        if model.cards.isEmpty {
            drawEmptyHint()
        }
    }

    private func drawGrid(_ dirty: NSRect, dark: Bool) {
        var step: CGFloat = 24
        while step * scale < 14 {
            step *= 2
        }
        // Incluye puntos cuyo centro queda justo fuera del repintado parcial.
        let area = dirty.insetBy(dx: -1, dy: -1)
        let world = worldRect(area)
        let viewStep = step * scale
        let firstX = (ceil(world.minX / step) * step - origin.x) * scale
        let firstY = (ceil(world.minY / step) * step - origin.y) * scale
        let dot: CGFloat = scale >= 0.6 ? 1.6 : 1.2
        var rects: [CGRect] = []
        rects.reserveCapacity(Int((dirty.width / viewStep + 2) * (dirty.height / viewStep + 2)))
        var y = firstY
        while y <= area.maxY {
            var x = firstX
            while x <= area.maxX {
                rects.append(CGRect(x: x - dot / 2, y: y - dot / 2, width: dot, height: dot))
                x += viewStep
            }
            y += viewStep
        }
        CanvasColors.dot(dark).setFill()
        NSGraphicsContext.current?.cgContext.fill(rects)
    }

    private static let fadeGradient = CGGradient(
        colorsSpace: CGColorSpace(name: CGColorSpace.genericGrayGamma2_2),
        colors: [CGColor(gray: 0, alpha: 1), CGColor(gray: 0, alpha: 0)] as CFArray,
        locations: [0, 1])

    /// Las tarjetas y los puntos se desvanecen al llegar a la barra de arriba (y a
    /// la barra lateral), como el contenido bajo las barras de macOS. Borra lo ya
    /// pintado para que asome el fondo de la ventana.
    private func fadeEdges(_ dirty: CGRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext, let gradient = CanvasView.fadeGradient else { return }
        let band: CGFloat = 16
        var edges = [(rect: CGRect(x: 0, y: 0, width: bounds.width, height: band),
                      end: CGPoint(x: 0, y: band))]
        if fadesLeadingEdge {
            edges.append((rect: CGRect(x: 0, y: 0, width: band, height: bounds.height),
                          end: CGPoint(x: band, y: 0)))
        }
        for edge in edges where edge.rect.intersects(dirty) {
            ctx.saveGState()
            ctx.clip(to: edge.rect)
            ctx.setBlendMode(.destinationOut)
            ctx.drawLinearGradient(gradient, start: .zero, end: edge.end, options: [])
            ctx.restoreGState()
        }
    }

    private func drawCard(_ card: Card, _ r: CGRect, dark: Bool) {
        let color = CardPalette.color(card.color)
        let path = NSBezierPath(roundedRect: r, xRadius: CardStyle.cornerRadius, yRadius: CardStyle.cornerRadius)
        CardPalette.fill(color, dark: dark).setFill()
        path.fill()
        CardPalette.border(color, dark: dark).setStroke()
        path.lineWidth = 1
        path.stroke()

        let editing = session?.cardId == card.id
        if !editing {
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(rect: r).addClip()
            layout(for: card).draw(at: r.origin)
            NSGraphicsContext.restoreGraphicsState()
        }

        if card.id == flashCard {
            let glow = NSBezierPath(roundedRect: r.insetBy(dx: -5 / scale, dy: -5 / scale),
                                    xRadius: CardStyle.cornerRadius + 4, yRadius: CardStyle.cornerRadius + 4)
            NSColor.systemYellow.withAlphaComponent(0.85).setStroke()
            glow.lineWidth = 4 / scale
            glow.stroke()
        }
        if selectedCards.contains(card.id) || editing {
            let outline = NSBezierPath(roundedRect: r.insetBy(dx: -1.5 / scale, dy: -1.5 / scale),
                                       xRadius: CardStyle.cornerRadius + 1, yRadius: CardStyle.cornerRadius + 1)
            NSColor.controlAccentColor.setStroke()
            outline.lineWidth = 2 / scale
            outline.stroke()
            if selectedCards.count == 1, !editing, case .none = drag {
                drawResizeGrip(r)
            }
        }
        if case let .connecting(_, _, _, target) = drag, target == card.id {
            let outline = NSBezierPath(roundedRect: r.insetBy(dx: -3 / scale, dy: -3 / scale),
                                       xRadius: CardStyle.cornerRadius + 2, yRadius: CardStyle.cornerRadius + 2)
            NSColor.controlAccentColor.withAlphaComponent(0.6).setStroke()
            outline.lineWidth = 3 / scale
            outline.stroke()
        }
    }

    private func drawResizeGrip(_ r: CGRect) {
        let s = 4 / scale
        let path = NSBezierPath()
        for k in 1...2 {
            let d = CGFloat(k) * s
            path.move(to: CGPoint(x: r.maxX - d - 2 / scale, y: r.maxY - 2 / scale))
            path.line(to: CGPoint(x: r.maxX - 2 / scale, y: r.maxY - d - 2 / scale))
        }
        NSColor.controlAccentColor.setStroke()
        path.lineWidth = 1.5 / scale
        path.lineCapStyle = .round
        path.stroke()
    }

    private func drawGroup(_ card: Card, _ r: CGRect, dark: Bool) {
        let color = CardPalette.color(card.color) ?? (dark ? NSColor(white: 1, alpha: 1) : NSColor(white: 0, alpha: 1))
        let path = NSBezierPath(roundedRect: r, xRadius: 12, yRadius: 12)
        color.withAlphaComponent(0.05).setFill()
        path.fill()
        color.withAlphaComponent(selectedCards.contains(card.id) ? 0.9 : 0.3).setStroke()
        path.lineWidth = selectedCards.contains(card.id) ? 2 / scale : 1
        path.stroke()
        if !card.text.isEmpty {
            let label = NSAttributedString(string: card.text, attributes: [
                .font: NSFont.systemFont(ofSize: 15, weight: .semibold),
                .foregroundColor: NSColor.secondaryLabelColor,
            ])
            label.draw(at: CGPoint(x: r.minX + 12, y: r.minY + 8))
        }
    }

    func curve(for arrow: Arrow) -> ArrowCurve? {
        let from = displayRect(arrow.from)
        let to = displayRect(arrow.to)
        guard !from.isNull, !to.isNull else { return nil }
        return ArrowCurve(from: from, arrow.fromSide, to: to, arrow.toSide)
    }

    private func drawArrow(_ arrow: Arrow, visible: CGRect, dark: Bool) {
        guard let curve = curve(for: arrow), curve.bounds.insetBy(dx: -20, dy: -20).intersects(visible) else { return }
        let selected = selectedArrows.contains(arrow.id)
        let color = selected ? NSColor.controlAccentColor : (CardPalette.color(arrow.color) ?? CanvasColors.arrow(dark))
        let headSize: CGFloat = 11
        let path = curve.strokePath(trimStart: arrow.fromEnd == .arrow ? headSize * 0.7 : 0,
                                    trimEnd: arrow.toEnd == .arrow ? headSize * 0.7 : 0)
        path.lineWidth = selected ? 3 : 2
        path.lineCapStyle = .round
        color.setStroke()
        path.stroke()
        color.setFill()
        if arrow.toEnd == .arrow {
            ArrowCurve.head(tip: curve.p3, direction: curve.endDirection, size: headSize).fill()
        }
        if arrow.fromEnd == .arrow {
            let back = CGVector(dx: -curve.startDirection.dx, dy: -curve.startDirection.dy)
            ArrowCurve.head(tip: curve.p0, direction: back, size: headSize).fill()
        }
    }

    func labelRect(for arrow: Arrow) -> CGRect? {
        guard arrow.label?.isEmpty == false, let curve = curve(for: arrow) else { return nil }
        return model?.labelRect(for: arrow, on: curve)
    }

    static let labelFont = BoardModel.labelFont

    private func drawLabel(_ arrow: Arrow, visible: CGRect, dark: Bool) {
        guard labelArrow != arrow.id, let label = arrow.label, let r = labelRect(for: arrow), r.intersects(visible) else { return }
        let pill = NSBezierPath(roundedRect: r, xRadius: r.height / 2, yRadius: r.height / 2)
        CanvasColors.chip(dark).setFill()
        pill.fill()
        (selectedArrows.contains(arrow.id) ? NSColor.controlAccentColor : NSColor.separatorColor).setStroke()
        pill.lineWidth = 1
        pill.stroke()
        NSAttributedString(string: label, attributes: [
            .font: CanvasView.labelFont,
            .foregroundColor: NSColor.secondaryLabelColor,
        ]).draw(at: CGPoint(x: r.minX + 7, y: r.minY + 3))
    }

    private func drawConnectionDraft(dark: Bool) {
        guard case let .connecting(from, side, current, target) = drag, let model, let fromRect = model.rect(from) else { return }
        let curve: ArrowCurve
        if let target, let toRect = model.rect(target) {
            let sides = ArrowCurve.bestSides(fromRect, toRect)
            curve = ArrowCurve(from: fromRect, sides.0, to: toRect, sides.1)
        } else {
            curve = ArrowCurve(from: fromRect, side, toPoint: current)
        }
        let path = curve.strokePath(trimStart: 0, trimEnd: 7)
        path.lineWidth = 2
        path.setLineDash([6, 4], count: 2, phase: 0)
        NSColor.controlAccentColor.setStroke()
        path.stroke()
        NSColor.controlAccentColor.setFill()
        ArrowCurve.head(tip: curve.p3, direction: curve.endDirection, size: 10).fill()
    }

    /// Los 4 puntos para conectar, en la tarjeta bajo el ratón.
    private func drawHandles(dark: Bool) {
        guard session == nil, case .none = drag, let id = hoverCard,
              let card = model?.cards[id], card.kind != "group" else { return }
        let r = displayRect(id)
        let radius = 5 / scale
        for side in [Side.top, .right, .bottom, .left] {
            let p = ArrowCurve.anchor(r, side)
            let dot = NSBezierPath(ovalIn: CGRect(x: p.x - radius, y: p.y - radius, width: radius * 2, height: radius * 2))
            CanvasColors.chip(dark).setFill()
            dot.fill()
            NSColor.controlAccentColor.setStroke()
            dot.lineWidth = 1.6 / scale
            dot.stroke()
        }
    }

    private func drawEmptyHint() {
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        style.lineSpacing = 4
        let text = NSAttributedString(string: "Doble clic para escribir una idea\n⌘V pega una lista · Tab crea una idea conectada", attributes: [
            .font: NSFont.systemFont(ofSize: 13),
            .foregroundColor: NSColor.tertiaryLabelColor,
            .paragraphStyle: style,
        ])
        let size = text.boundingRect(with: NSSize(width: 420, height: 200), options: [.usesLineFragmentOrigin]).size
        text.draw(with: CGRect(x: bounds.midX - 210, y: bounds.midY - size.height / 2 - 20, width: 420, height: size.height + 4),
                  options: [.usesLineFragmentOrigin])
    }

    // MARK: Animación de «Ordenar» y resaltado

    func animate(from previous: [String: CGPoint]) {
        guard let model else { return }
        var offsets: [String: CGVector] = [:]
        for (id, old) in previous {
            guard let card = model.cards[id] else { continue }
            let dx = old.x - card.x, dy = old.y - card.y
            if dx != 0 || dy != 0 {
                offsets[id] = CGVector(dx: dx, dy: dy)
            }
        }
        guard !offsets.isEmpty else { return }
        animation = (offsets, CACurrentMediaTime(), 0.32)
        animationTimer?.invalidate()
        animationTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 60, repeats: true) { [weak self] timer in
            guard let self, let animation = self.animation else {
                timer.invalidate()
                return
            }
            if CACurrentMediaTime() - animation.start >= animation.duration {
                self.animation = nil
                timer.invalidate()
            }
            self.needsDisplay = true
        }
    }

    func flash(_ id: String) {
        flashCard = id
        needsDisplay = true
        flashTimer?.invalidate()
        flashTimer = Timer.scheduledTimer(withTimeInterval: 1.6, repeats: false) { [weak self] _ in
            self?.flashCard = nil
            self?.needsDisplay = true
        }
    }
}
