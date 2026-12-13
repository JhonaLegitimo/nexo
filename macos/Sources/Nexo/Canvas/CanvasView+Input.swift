import AppKit
import Carbon.HIToolbox

// Ratón, teclado, menús contextuales y órdenes del lienzo.
extension CanvasView {
    // MARK: Qué hay bajo el puntero

    func cardHit(_ w: CGPoint, margin: CGFloat = 0) -> String? {
        guard let model else { return nil }
        var group: String?
        for id in model.order.reversed() {
            guard let card = model.cards[id] else { continue }
            let r = displayRect(id)
            if card.kind == "group" {
                // Un grupo solo se toma por su franja de título.
                if group == nil, CGRect(x: r.minX, y: r.minY, width: r.width, height: min(r.height, 34)).contains(w) {
                    group = id
                }
                continue
            }
            if r.insetBy(dx: -margin, dy: -margin).contains(w) {
                return id
            }
        }
        return group
    }

    func arrowHit(_ w: CGPoint) -> String? {
        guard let model else { return nil }
        let tolerance = 7 / scale
        for id in model.arrowOrder.reversed() {
            guard let arrow = model.arrows[id] else { continue }
            if let label = labelRect(for: arrow), label.contains(w) {
                return id
            }
            guard let curve = curve(for: arrow),
                  curve.bounds.insetBy(dx: -tolerance, dy: -tolerance).contains(w),
                  curve.distance(to: w) <= tolerance else { continue }
            return id
        }
        return nil
    }

    func handleHit(_ v: CGPoint) -> (String, Side)? {
        guard session == nil, let id = hoverCard, let card = model?.cards[id], card.kind != "group" else { return nil }
        let r = displayRect(id)
        for side in [Side.right, .left, .bottom, .top] {
            let p = toView(ArrowCurve.anchor(r, side))
            if hypot(p.x - v.x, p.y - v.y) <= 9 {
                return (id, side)
            }
        }
        return nil
    }

    func resizeHit(_ v: CGPoint) -> String? {
        guard session == nil, selectedCards.count == 1, let id = selectedCards.first, model?.cards[id] != nil else { return nil }
        let r = viewRect(displayRect(id))
        return hypot(r.maxX - v.x, r.maxY - v.y) <= 11 ? id : nil
    }

    func checkboxHit(_ id: String, _ w: CGPoint) -> Int? {
        guard let card = model?.cards[id], card.kind == "text" else { return nil }
        let r = displayRect(id)
        return layout(for: card).checkboxLine(at: CGPoint(x: w.x - r.minX, y: w.y - r.minY))
    }

    var primarySelection: String? {
        if let anchorCard, selectedCards.contains(anchorCard) { return anchorCard }
        return selectedCards.count == 1 ? selectedCards.first : nil
    }

    func select(_ id: String?) {
        selectedCards = id.map { [$0] } ?? []
        selectedArrows = []
        anchorCard = id
        needsDisplay = true
    }

    // MARK: Ratón

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking {
            removeTrackingArea(tracking)
        }
        let area = NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        tracking = area
    }

    override func mouseMoved(with event: NSEvent) {
        let (v, w) = locate(event)
        updateHover(w)
        updateCursor(v, w)
    }

    /// La tarjeta bajo el ratón muestra sus asas para conectar.
    func updateHover(_ w: CGPoint) {
        var hover: String?
        if session == nil, case .none = drag, let id = cardHit(w, margin: 10 / scale), model?.cards[id]?.kind != "group" {
            hover = id
        }
        if hover != hoverCard {
            hoverCard = hover
            needsDisplay = true
        }
    }

    override func mouseExited(with event: NSEvent) {
        if hoverCard != nil {
            hoverCard = nil
            needsDisplay = true
        }
    }

    func updateCursor(_ v: CGPoint, _ w: CGPoint) {
        if let host = editorHost, host.superview != nil, host.frame.contains(v) { return }
        if let field = labelField, field.superview != nil, field.frame.contains(v) { return }
        if spaceDown {
            NSCursor.openHand.set()
        } else if resizeHit(v) != nil {
            NSCursor.resizeLeftRight.set()
        } else if handleHit(v) != nil {
            NSCursor.crosshair.set()
        } else if let id = cardHit(w), checkboxHit(id, w) != nil {
            NSCursor.pointingHand.set()
        } else {
            NSCursor.arrow.set()
        }
    }

    override func mouseDown(with event: NSEvent) {
        let (v, w) = locate(event)
        if labelArrow != nil {
            endLabelEdit(commit: true)
        }
        if session != nil {
            endEditing()
        }
        window?.makeFirstResponder(self)
        // Sin un movimiento previo (panel recién abierto bajo el ratón) las asas
        // no estarían activas.
        updateHover(w)
        let additive = event.modifierFlags.contains(.shift) || event.modifierFlags.contains(.command)

        if spaceDown || event.modifierFlags.contains(.option) && cardHit(w) == nil {
            drag = .panning(last: v)
            NSCursor.closedHand.set()
            return
        }
        if event.clickCount == 2 {
            doubleClick(at: w)
            return
        }
        if let (id, side) = handleHit(v) {
            drag = .connecting(from: id, side: side, current: w, target: nil)
            needsDisplay = true
            return
        }
        if let id = resizeHit(v), let r = model?.rect(id) {
            drag = .resizing(id: id, start: w, original: r, group: newGroup())
            return
        }
        if let id = cardHit(w) {
            if !additive, let line = checkboxHit(id, w) {
                toggleCheckbox(id, line: line)
                return
            }
            if additive {
                if selectedCards.contains(id) {
                    selectedCards.remove(id)
                } else {
                    selectedCards.insert(id)
                    anchorCard = id
                }
            } else if !selectedCards.contains(id) {
                select(id)
            }
            if selectedCards.contains(id) {
                anchorCard = id
                drag = .moving(ids: Array(selectedCards), start: w, sent: .zero, group: newGroup(), clicked: id, moved: false)
            }
            needsDisplay = true
            return
        }
        if let id = arrowHit(w) {
            if additive {
                if selectedArrows.contains(id) { selectedArrows.remove(id) } else { selectedArrows.insert(id) }
            } else {
                selectedCards = []
                selectedArrows = [id]
            }
            needsDisplay = true
            return
        }
        if !additive {
            selectedCards = []
            selectedArrows = []
        }
        drag = .marquee(start: w, current: w, base: selectedCards)
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        let (v, w) = locate(event)
        switch drag {
        case .none:
            return
        case let .panning(last):
            origin.x -= (v.x - last.x) / scale
            origin.y -= (v.y - last.y) / scale
            drag = .panning(last: v)
            viewportChanged()
        case let .marquee(start, _, base):
            drag = .marquee(start: start, current: w, base: base)
            let rect = CGRect(corner: start, w)
            var picked = base
            if let model {
                for (id, card) in model.cards where card.kind != "group" {
                    if displayRect(id).intersects(rect) {
                        picked.insert(id)
                    }
                }
            }
            selectedCards = picked
            needsDisplay = true
        case let .moving(ids, start, sent, group, clicked, moved):
            let total = CGVector(dx: (w.x - start.x).rounded(), dy: (w.y - start.y).rounded())
            if !moved && hypot(total.dx * scale, total.dy * scale) < 3 {
                return
            }
            let step = CGVector(dx: total.dx - sent.dx, dy: total.dy - sent.dy)
            if step.dx != 0 || step.dy != 0 {
                perform(.move(ids: ids, dx: Double(step.dx), dy: Double(step.dy)), group: group)
            }
            drag = .moving(ids: ids, start: start, sent: total, group: group, clicked: clicked, moved: true)
        case let .resizing(id, start, original, group):
            guard let card = model?.cards[id] else { return }
            let width = max(80, (original.width + w.x - start.x).rounded())
            var height = original.height
            if card.kind == "text" {
                height = CardLayout(text: card.text, cardWidth: width, kind: card.kind).fitHeight
            } else {
                height = max(40, (original.height + w.y - start.y).rounded())
            }
            if width != card.width || height != card.height {
                perform(.setFrame(id: id, x: card.x, y: card.y, width: Double(width), height: Double(height)), group: group)
            }
        case let .connecting(from, side, _, _):
            var target = cardHit(w)
            if target == from || model?.cards[target ?? ""]?.kind == "group" {
                target = nil
            }
            drag = .connecting(from: from, side: side, current: w, target: target)
            needsDisplay = true
        }
    }

    override func mouseUp(with event: NSEvent) {
        let (v, w) = locate(event)
        let finished = drag
        drag = .none
        switch finished {
        case let .moving(_, _, _, _, clicked, moved):
            let additive = event.modifierFlags.contains(.shift) || event.modifierFlags.contains(.command)
            if !moved && !additive && event.clickCount == 1 {
                select(clicked)
            }
        case let .connecting(from, side, current, target):
            if let target {
                perform(.connect(from: from, to: target, label: nil))
                select(target)
            } else if let fromRect = model?.rect(from) {
                let a = toView(ArrowCurve.anchor(fromRect, side))
                let b = toView(current)
                if hypot(b.x - a.x, b.y - a.y) > 30 {
                    createConnectedCard(from: from, at: current, side: side)
                }
            }
        case .panning:
            NSCursor.arrow.set()
        default:
            break
        }
        needsDisplay = true
        updateCursor(v, w)
    }

    override func otherMouseDown(with event: NSEvent) {
        drag = .panning(last: locate(event).view)
    }

    override func otherMouseDragged(with event: NSEvent) {
        mouseDragged(with: event)
    }

    override func otherMouseUp(with event: NSEvent) {
        drag = .none
    }

    private func doubleClick(at w: CGPoint) {
        if let id = cardHit(w), let card = model?.cards[id] {
            switch card.kind {
            case "text":
                beginEditing(id)
            case "link":
                if let url = URL(string: card.text) { NSWorkspace.shared.open(url) }
            case "file":
                NSWorkspace.shared.open(URL(fileURLWithPath: bridge.dataDir).appendingPathComponent(card.text))
            default:
                break
            }
            return
        }
        if let id = arrowHit(w) {
            beginLabelEdit(id)
            return
        }
        createCard(at: CGPoint(x: w.x - CardStyle.defaultWidth / 2, y: w.y - CardStyle.minHeight / 2))
    }

    override func scrollWheel(with event: NSEvent) {
        // Con dos dedos apoyados macOS aún no sabe si será desplazamiento o
        // pellizco; si lo cancela sin empezar, no era desplazamiento.
        if event.phase.contains(.mayBegin) {
            fingerPinch = FingerPinch()
        } else if event.phase.contains(.began) {
            fingerPinch.allowed = false
        } else if event.phase.contains(.cancelled) {
            fingerPinch.allowed = true
        }
        let v = convert(event.locationInWindow, from: nil)
        if event.modifierFlags.contains(.command) || event.modifierFlags.contains(.control) {
            let delta = event.hasPreciseScrollingDeltas ? event.scrollingDeltaY * 0.01 : event.scrollingDeltaY * 0.08
            zoom(to: scale * exp(delta), around: v)
            return
        }
        var dx = event.scrollingDeltaX
        var dy = event.scrollingDeltaY
        if !event.hasPreciseScrollingDeltas {
            dx *= 14
            dy *= 14
        }
        origin.x -= dx / scale
        origin.y -= dy / scale
        viewportChanged()
    }

    /// Pellizco. Lo reparte el panel (FloatingPanel.sendEvent), esté el puntero sobre
    /// el lienzo, una tarjeta en edición o las barras.
    func pinch(_ magnification: CGFloat, at windowPoint: CGPoint) {
        fingerPinch.systemSeen = true
        zoom(to: scale * (1 + magnification), around: zoomAnchor(windowPoint))
    }

    // MARK: Pellizco con los dedos

    // macOS manda su pellizco solo a la app que está delante. Si Nexo no lo está
    // (no se dejó activar), el zoom sale de la distancia entre los dos dedos, y
    // solo cuando macOS ya descartó que fuera un desplazamiento.

    override func touchesBegan(with event: NSEvent) {
        fingerPinch.lastDistance = nil
    }

    override func touchesMoved(with event: NSEvent) {
        guard fingerPinch.allowed, !fingerPinch.systemSeen, !NSApp.isFrontmost else {
            fingerPinch.lastDistance = nil
            return
        }
        let touches = event.touches(matching: .touching, in: self)
        guard touches.count == 2 else {
            fingerPinch.lastDistance = nil
            return
        }
        // En puntos del trackpad: las posiciones normalizadas deforman la distancia.
        let p = touches.map {
            CGPoint(x: $0.normalizedPosition.x * $0.deviceSize.width, y: $0.normalizedPosition.y * $0.deviceSize.height)
        }
        let distance = hypot(p[0].x - p[1].x, p[0].y - p[1].y)
        if let last = fingerPinch.lastDistance, last > 1, distance > 1 {
            if !fingerPinch.logged {  // DIAGNÓSTICO-PELLIZCO
                fingerPinch.logged = true
                GestureLog.write("  pellizco con los dedos (Nexo no está delante)")
            }
            let anchor = convert(window?.mouseLocationOutsideOfEventStream ?? .zero, from: nil)
            zoom(to: scale * distance / last, around: bounds.contains(anchor) ? anchor : bounds.center)
        }
        fingerPinch.lastDistance = distance
    }

    override func touchesEnded(with event: NSEvent) {
        fingerPinch.lastDistance = nil
        if event.touches(matching: .touching, in: self).isEmpty {
            fingerPinch.allowed = false
        }
    }

    override func touchesCancelled(with event: NSEvent) {
        fingerPinch.lastDistance = nil
        fingerPinch.allowed = false
    }

    /// Doble toque con dos dedos: tamaño real o ver todo.
    func smartZoom(at windowPoint: CGPoint) {
        if abs(scale - 1) > 0.01 {
            zoom(to: 1, around: zoomAnchor(windowPoint))
        } else {
            zoomToFit(maxScale: 1.5)
        }
    }

    /// El zoom se centra en el puntero, o en el centro del lienzo si está fuera.
    private func zoomAnchor(_ windowPoint: CGPoint) -> CGPoint {
        let p = convert(windowPoint, from: nil)
        return bounds.contains(p) ? p : bounds.center
    }

    // MARK: Teclado

    override func keyDown(with event: NSEvent) {
        let flags = event.modifierFlags.intersection([.command, .shift, .option, .control])
        switch Int(event.keyCode) {
        case kVK_Tab:
            if flags.contains(.shift) { addSibling() } else { addChild() }
        case kVK_Return, kVK_ANSI_KeypadEnter:
            if let id = primarySelection {
                beginEditing(id)
            } else {
                newCardAtCenter()
            }
        case kVK_Escape:
            if !selectedCards.isEmpty || !selectedArrows.isEmpty {
                select(nil)
            } else {
                controller?.hide()
            }
        case kVK_Delete, kVK_ForwardDelete:
            deleteSelection()
        case kVK_LeftArrow:
            arrowKey(.left, nudge: flags.contains(.option))
        case kVK_RightArrow:
            arrowKey(.right, nudge: flags.contains(.option))
        case kVK_UpArrow:
            arrowKey(.top, nudge: flags.contains(.option))
        case kVK_DownArrow:
            arrowKey(.bottom, nudge: flags.contains(.option))
        case kVK_Space where flags.isEmpty:
            if !spaceDown {
                spaceDown = true
                NSCursor.openHand.set()
            }
        default:
            // Escribir con una tarjeta elegida la edita; sin nada elegido crea una.
            if isTyping(event) {
                typeToEdit(event)
            } else {
                super.keyDown(with: event)
            }
        }
    }

    private func isTyping(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.isDisjoint(with: [.command, .control]), let chars = event.characters else { return false }
        if chars.isEmpty {
            return true // tecla muerta (´ ¨ ^): empieza una letra acentuada
        }
        return chars.unicodeScalars.allSatisfy { scalar in
            !CharacterSet.controlCharacters.contains(scalar) && !(0xF700...0xF8FF).contains(scalar.value)
        }
    }

    override func keyUp(with event: NSEvent) {
        if Int(event.keyCode) == kVK_Space {
            spaceDown = false
            NSCursor.arrow.set()
        } else {
            super.keyUp(with: event)
        }
    }

    private func typeToEdit(_ event: NSEvent) {
        if let id = primarySelection, model?.cards[id]?.kind == "text" {
            beginEditing(id)
        } else {
            newCardAtCenter()
        }
        if let textView = editorHost?.textView, session != nil {
            textView.keyDown(with: event)
        }
    }

    private func arrowKey(_ direction: Side, nudge: Bool) {
        if nudge {
            guard !selectedCards.isEmpty else { return }
            let step: Double = 10
            let (dx, dy): (Double, Double)
            switch direction {
            case .left: (dx, dy) = (-step, 0)
            case .right: (dx, dy) = (step, 0)
            case .top: (dx, dy) = (0, -step)
            case .bottom: (dx, dy) = (0, step)
            }
            perform(.move(ids: Array(selectedCards), dx: dx, dy: dy), group: "nudge")
            return
        }
        navigate(direction)
    }

    /// Elige la tarjeta más cercana en esa dirección.
    func navigate(_ direction: Side) {
        guard let model else { return }
        guard let current = primarySelection, let from = model.rect(current) else {
            let c = toWorld(bounds.center)
            let nearest = model.cards.values.filter { $0.kind != "group" }.min { a, b in
                hypot(a.x + a.width / 2 - c.x, a.y + a.height / 2 - c.y) < hypot(b.x + b.width / 2 - c.x, b.y + b.height / 2 - c.y)
            }
            if let nearest {
                select(nearest.id)
                ensureVisible(model.rect(nearest.id) ?? .null)
            }
            return
        }
        var best: (id: String, score: CGFloat)?
        for (id, card) in model.cards where id != current && card.kind != "group" {
            let dx = card.x + card.width / 2 - from.midX
            let dy = card.y + card.height / 2 - from.midY
            let along: CGFloat, across: CGFloat
            switch direction {
            case .right: (along, across) = (dx, dy)
            case .left: (along, across) = (-dx, dy)
            case .bottom: (along, across) = (dy, dx)
            case .top: (along, across) = (-dy, dx)
            }
            guard along > 1 else { continue }
            let score = along + abs(across) * 2
            if best == nil || score < best!.score {
                best = (id, score)
            }
        }
        if let best {
            select(best.id)
            ensureVisible(model.rect(best.id) ?? .null)
        }
    }

    // MARK: Órdenes

    /// Punto libre cerca de `p` (baja hasta no tocar otra tarjeta).
    func freeSpot(_ p: CGPoint, width: CGFloat, height: CGFloat) -> CGPoint {
        guard let model else { return p }
        var y = p.y
        for _ in 0..<500 {
            let probe = CGRect(x: p.x, y: y, width: width, height: height).insetBy(dx: -12, dy: -12)
            guard let hit = model.cards.values.first(where: {
                $0.kind != "group" && CGRect(x: $0.x, y: $0.y, width: $0.width, height: $0.height).intersects(probe)
            }) else { break }
            y = hit.y + hit.height + 24
        }
        return CGPoint(x: p.x.rounded(), y: y.rounded())
    }

    func newCardAtCenter() {
        guard model != nil else { return }
        endEditing()
        let c = toWorld(CGPoint(x: bounds.midX, y: bounds.height * 0.4))
        let p = freeSpot(CGPoint(x: c.x - CardStyle.defaultWidth / 2, y: c.y - CardStyle.minHeight / 2),
                         width: CardStyle.defaultWidth, height: CardStyle.minHeight)
        createCard(at: p)
    }

    func createCard(at p: CGPoint, color: String? = nil) {
        let group = newGroup()
        guard let delta = perform(.addCard(x: Double(p.x.rounded()), y: Double(p.y.rounded()), width: 0, height: 0,
                                           text: "", color: color), group: group),
              let id = delta.created.first else { return }
        beginEditing(id, group: group, isNew: true)
    }

    /// Soltar una flecha en vacío crea una idea nueva ya conectada.
    private func createConnectedCard(from: String, at p: CGPoint, side: Side) {
        let group = newGroup()
        let w = CardStyle.defaultWidth, h = CardStyle.minHeight
        let x: CGFloat
        let y: CGFloat
        switch side {
        case .left: (x, y) = (p.x - w, p.y - h / 2)
        case .top: (x, y) = (p.x - w / 2, p.y - h)
        case .bottom: (x, y) = (p.x - w / 2, p.y)
        case .right: (x, y) = (p.x, p.y - h / 2)
        }
        guard let delta = perform(.addCard(x: Double(x.rounded()), y: Double(y.rounded()), width: 0, height: 0,
                                           text: "", color: nil), group: group),
              let id = delta.created.first else { return }
        perform(.connect(from: from, to: id, label: nil), group: group)
        beginEditing(id, group: group, isNew: true)
    }

    func addChild() {
        guard let id = primarySelection, model?.cards[id]?.kind == "text" else {
            NSSound.beep()
            return
        }
        let group = newGroup()
        if let delta = perform(.addConnected(from: id, text: ""), group: group), let new = delta.created.first {
            beginEditing(new, group: group, isNew: true)
        }
    }

    func addSibling() {
        guard let id = primarySelection, model?.cards[id]?.kind == "text" else {
            NSSound.beep()
            return
        }
        let group = newGroup()
        if let delta = perform(.addSibling(of: id, text: ""), group: group), let new = delta.created.first {
            beginEditing(new, group: group, isNew: true)
        }
    }

    func deleteSelection() {
        let ids = Array(selectedCards) + Array(selectedArrows)
        guard !ids.isEmpty else {
            NSSound.beep()
            return
        }
        perform(.delete(ids: ids))
        select(nil)
    }

    func duplicateSelection() {
        endEditing()
        guard !selectedCards.isEmpty else {
            NSSound.beep()
            return
        }
        if let delta = perform(.duplicate(ids: Array(selectedCards), dx: 30, dy: 30)) {
            selectedCards = Set(delta.created)
            selectedArrows = []
            anchorCard = delta.created.first
        }
    }

    /// «Ordenar»: todo el tablero, o solo las tarjetas elegidas si son 2 o más.
    func arrange() {
        guard let model, model.cards.count >= 2 else { return }
        endEditing()
        let ids = selectedCards.count >= 2 ? Array(selectedCards) : []
        var before: [String: CGPoint] = [:]
        for card in model.cards.values {
            before[card.id] = CGPoint(x: card.x, y: card.y)
        }
        guard perform(.arrange(ids: ids)) != nil else { return }
        animate(from: before)
        if let all = model.bounds, !visibleWorld.contains(all) {
            zoomToFit(maxScale: max(scale, 0.5))
        }
    }

    func setColor(_ color: String?) {
        let ids = Array(selectedCards) + Array(selectedArrows)
        guard !ids.isEmpty else { return }
        perform(.setColor(ids: ids, color: color))
    }

    func toggleCheckbox(_ id: String, line: Int) {
        guard let card = model?.cards[id] else { return }
        perform(.setText(id: id, text: CardLayout.toggleCheckbox(in: card.text, line: line)))
    }

    /// Una tarjeta por línea; la sangría se vuelve flecha.
    func pasteList(at point: CGPoint? = nil) {
        guard let text = NSPasteboard.general.string(forType: .string) else {
            NSSound.beep()
            return
        }
        pasteList(text: text, at: point)
    }

    /// Cada línea es una tarjeta; la sangría se vuelve una flecha.
    func pasteList(text: String, at point: CGPoint? = nil) {
        endEditing()
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            NSSound.beep()
            return
        }
        let target = point ?? pastePoint()
        guard let delta = perform(.pasteList(text: text, x: Double(target.x), y: Double(target.y))) else { return }
        selectedCards = Set(delta.created)
        selectedArrows = []
        anchorCard = delta.created.first
        if let block = model?.bounds(of: delta.created) {
            ensureVisible(block)
        }
    }

    private func pastePoint() -> CGPoint {
        if let window {
            let v = convert(window.mouseLocationOutsideOfEventStream, from: nil)
            if bounds.contains(v) {
                return toWorld(v)
            }
        }
        let c = toWorld(CGPoint(x: bounds.midX, y: bounds.height * 0.3))
        return CGPoint(x: c.x - CardStyle.defaultWidth / 2, y: c.y)
    }

    /// Selecciona y muestra una tarjeta (resultado de búsqueda).
    func focus(card id: String) {
        guard let r = model?.rect(id) else { return }
        select(id)
        if !visibleWorld.insetBy(dx: 30 / scale, dy: 30 / scale).contains(r) {
            center(on: r.center)
        }
        flash(id)
    }

    /// Las tarjetas elegidas como lista con sangría, siguiendo las flechas.
    func outlineText() -> String? {
        guard let model, !selectedCards.isEmpty else { return nil }
        let ids = selectedCards.filter { model.cards[$0]?.kind != "group" }
        if ids.count == 1, let only = ids.first {
            return model.cards[only]?.text
        }
        func position(_ id: String) -> (CGFloat, CGFloat) {
            let c = model.cards[id]
            return (c?.y ?? 0, c?.x ?? 0)
        }
        var children: [String: [String]] = [:]
        var hasParent = Set<String>()
        for arrow in model.arrows.values where ids.contains(arrow.from) && ids.contains(arrow.to) {
            children[arrow.from, default: []].append(arrow.to)
            hasParent.insert(arrow.to)
        }
        let roots = ids.filter { !hasParent.contains($0) }.sorted { position($0) < position($1) }
        var lines: [String] = []
        var seen = Set<String>()
        func emit(_ id: String, depth: Int) {
            guard !seen.contains(id), let card = model.cards[id] else { return }
            seen.insert(id)
            let indent = String(repeating: "\t", count: depth)
            let textLines = card.text.components(separatedBy: "\n")
            lines.append(indent + "- " + (textLines.first ?? ""))
            for extra in textLines.dropFirst() {
                lines.append(indent + "  " + extra)
            }
            for child in (children[id] ?? []).sorted(by: { position($0) < position($1) }) {
                emit(child, depth: depth + 1)
            }
        }
        for root in roots {
            emit(root, depth: 0)
        }
        for id in ids.sorted(by: { position($0) < position($1) }) where !seen.contains(id) {
            emit(id, depth: 0)
        }
        return lines.joined(separator: "\n")
    }

    // MARK: Acciones de edición estándar (⌘C, ⌘V, ⌘Z…)

    @objc func copy(_ sender: Any?) {
        guard let text = outlineText(), !text.isEmpty else {
            NSSound.beep()
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    @objc func cut(_ sender: Any?) {
        copy(sender)
        deleteSelection()
    }

    @objc func paste(_ sender: Any?) {
        pasteList()
    }

    @objc override func selectAll(_ sender: Any?) {
        guard let model else { return }
        selectedCards = Set(model.cards.values.filter { $0.kind != "group" }.map(\.id))
        selectedArrows = []
        needsDisplay = true
    }

    @objc func undo(_ sender: Any?) {
        if session != nil {
            if editorUndo.canUndo { editorUndo.undo() } else { endEditing() }
            return
        }
        guard let model else { return }
        do {
            if let delta = try bridge.core.undo(board: model.id) {
                absorb(delta)
                reveal(delta)
            } else {
                NSSound.beep()
            }
        } catch {
            controller?.showBanner(error.nexoMessage)
        }
    }

    @objc func redo(_ sender: Any?) {
        if session != nil {
            if editorUndo.canRedo { editorUndo.redo() }
            return
        }
        guard let model else { return }
        do {
            if let delta = try bridge.core.redo(board: model.id) {
                absorb(delta)
                reveal(delta)
            } else {
                NSSound.beep()
            }
        } catch {
            controller?.showBanner(error.nexoMessage)
        }
    }

    /// Si lo que cambió al deshacer no está a la vista, lleva la vista allí.
    private func reveal(_ delta: BoardDelta) {
        guard let model else { return }
        let ids = delta.cards.map(\.id)
        guard let changed = model.bounds(of: ids) else { return }
        let visible = visibleWorld
        if !ids.contains(where: { model.rect($0).map(visible.intersects) ?? false }) {
            center(on: changed.center)
        }
    }

    // MARK: Menú contextual

    override func menu(for event: NSEvent) -> NSMenu? {
        let w = locate(event).world
        if session != nil {
            endEditing()
        }
        let menu = NSMenu()
        if let id = cardHit(w), let card = model?.cards[id] {
            if !selectedCards.contains(id) {
                select(id)
            }
            if card.kind == "text" {
                menu.addItem(ActionItem("Editar", key: "\r", modifiers: []) { [weak self] in self?.beginEditing(id) })
                menu.addItem(ActionItem("Nueva idea conectada", key: "\t", modifiers: []) { [weak self] in
                    self?.select(id)
                    self?.addChild()
                })
                menu.addItem(ActionItem("Idea hermana", key: "\t", modifiers: [.shift]) { [weak self] in
                    self?.select(id)
                    self?.addSibling()
                })
                menu.addItem(ActionItem("Lista de verificación", key: "l", modifiers: [.command, .shift]) { [weak self] in
                    self?.toggleChecklist()
                })
                menu.addItem(.separator())
            }
            menu.addItem(colorMenu())
            menu.addItem(ActionItem("Duplicar", key: "d") { [weak self] in self?.duplicateSelection() })
            menu.addItem(ActionItem("Traer al frente", modifiers: []) { [weak self] in
                guard let self else { return }
                self.perform(.toFront(ids: Array(self.selectedCards)))
            })
            if selectedCards.count >= 2 {
                menu.addItem(ActionItem("Ordenar estas tarjetas", key: "o", modifiers: [.command, .shift]) { [weak self] in
                    self?.arrange()
                })
            }
            menu.addItem(.separator())
            menu.addItem(ActionItem("Copiar texto", key: "c") { [weak self] in self?.copy(nil) })
            menu.addItem(ActionItem("Eliminar", key: "\u{8}", modifiers: []) { [weak self] in self?.deleteSelection() })
        } else if let id = arrowHit(w), let arrow = model?.arrows[id] {
            selectedCards = []
            selectedArrows = [id]
            needsDisplay = true
            menu.addItem(ActionItem("Etiqueta…", modifiers: []) { [weak self] in self?.beginLabelEdit(id) })
            menu.addItem(ActionItem("Invertir dirección", modifiers: []) { [weak self] in self?.perform(.reverse(id: id)) })
            let ends = NSMenuItem(title: "Puntas", action: nil, keyEquivalent: "")
            let endsMenu = NSMenu()
            let options: [(String, EndKind, EndKind)] = [
                ("Sin puntas", .plain, .plain), ("Una punta →", .plain, .arrow), ("Dos puntas ↔", .arrow, .arrow),
            ]
            for (title, fromEnd, toEnd) in options {
                let item = ActionItem(title, modifiers: []) { [weak self] in
                    self?.perform(.setEnds(id: id, fromEnd: fromEnd, toEnd: toEnd))
                }
                item.state = arrow.fromEnd == fromEnd && arrow.toEnd == toEnd ? .on : .off
                endsMenu.addItem(item)
            }
            ends.submenu = endsMenu
            menu.addItem(ends)
            menu.addItem(colorMenu())
            menu.addItem(.separator())
            menu.addItem(ActionItem("Eliminar flecha", key: "\u{8}", modifiers: []) { [weak self] in self?.deleteSelection() })
        } else {
            menu.addItem(ActionItem("Nueva idea aquí", modifiers: []) { [weak self] in
                self?.createCard(at: CGPoint(x: w.x - CardStyle.defaultWidth / 2, y: w.y - CardStyle.minHeight / 2))
            })
            let canPaste = NSPasteboard.general.string(forType: .string) != nil
            menu.addItem(ActionItem("Pegar lista aquí", key: "v", enabled: canPaste) { [weak self] in
                self?.pasteList(at: w)
            })
            menu.addItem(.separator())
            menu.addItem(ActionItem("Ordenar tablero", key: "o", modifiers: [.command, .shift],
                                    enabled: (model?.cards.count ?? 0) >= 2) { [weak self] in self?.arrange() })
            menu.addItem(ActionItem("Ver todo el tablero", key: "1") { [weak self] in self?.zoomToFit() })
            menu.addItem(ActionItem("Tamaño real", key: "0") { [weak self] in self?.zoomTo(1) })
        }
        return menu
    }

    private func colorMenu() -> NSMenuItem {
        let item = NSMenuItem(title: "Color", action: nil, keyEquivalent: "")
        let menu = NSMenu()
        menu.addItem(ActionItem("Sin color", modifiers: [], image: colorSwatch(nil)) { [weak self] in self?.setColor(nil) })
        for preset in CardPalette.presets {
            menu.addItem(ActionItem(preset.name, modifiers: [], image: colorSwatch(preset.color)) { [weak self] in
                self?.setColor(preset.id)
            })
        }
        item.submenu = menu
        return item
    }
}

/// Estado del pellizco calculado con los dedos (ver `touchesMoved`).
struct FingerPinch {
    /// macOS canceló el desplazamiento sin empezarlo: no era desplazamiento.
    var allowed = false
    /// Llegó el pellizco de macOS (Nexo está delante): no hace falta calcularlo.
    var systemSeen = false
    var lastDistance: CGFloat?
    var logged = false  // DIAGNÓSTICO-PELLIZCO
}
