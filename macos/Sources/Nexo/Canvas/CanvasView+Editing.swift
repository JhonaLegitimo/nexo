import AppKit

/// TextKit informa del intervalo real tras pegar, borrar o deshacer. Conserva
/// ese intervalo hasta que el editor termina de componer el texto.
final class EditorStyle: NSObject, NSTextStorageDelegate {
    private var edited: NSRange?

    func textStorage(_ textStorage: NSTextStorage, didProcessEditing mask: NSTextStorageEditActions,
                     range editedRange: NSRange, changeInLength delta: Int) {
        guard mask.contains(.editedCharacters) else { return }
        // Varias ediciones sin notificación intermedia (p. ej. dictado) pueden
        // desplazar el intervalo anterior. En ese caso se revisa toda la nota.
        edited = edited == nil ? editedRange : NSRange(location: 0, length: textStorage.length)
    }

    func apply(to storage: NSTextStorage?, wholeDocument: Bool = false) {
        guard let storage else { return }
        let change = edited
        edited = nil
        let ns = storage.mutableString
        var lines = NSRange(location: 0, length: ns.length)
        if !wholeDocument, let change, NSMaxRange(change) <= ns.length {
            // Insertar un salto puede dividir un título en dos líneas.
            let end = min(ns.length, NSMaxRange(change) + 1)
            lines = ns.lineRange(for: NSRange(location: change.location, length: end - change.location))
        }
        guard lines.length > 0 else { return }
        storage.beginEditing()
        storage.setAttributes(CardStyle.editorAttributes, range: lines)
        ns.enumerateSubstrings(in: lines, options: [.byLines, .substringNotRequired]) { _, range, _, _ in
            if let level = CardStyle.headingLevel(ns.substring(with: range)) {
                storage.addAttribute(.font, value: CardStyle.headingFont(level), range: range)
            }
        }
        storage.endEditing()
    }
}

/// Contenedor del editor. Su `bounds` se escala con el zoom del lienzo, así el
/// texto se edita al mismo tamaño con el que se dibuja.
final class EditorHost: NSView {
    let textView: NSTextView
    let style = EditorStyle()

    init() {
        let storage = NSTextStorage()
        let layoutManager = NSLayoutManager()
        storage.addLayoutManager(layoutManager)
        let container = NSTextContainer(size: NSSize(width: 200, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = false
        container.heightTracksTextView = false
        container.lineFragmentPadding = 0
        layoutManager.addTextContainer(container)
        // TextKit 1, NSTextView nativo: acentos con teclas muertas, ñ, corrector y dictado.
        textView = NSTextView(frame: NSRect(x: 0, y: 0, width: 200, height: 40), textContainer: container)
        super.init(frame: .zero)
        storage.delegate = style
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.isVerticallyResizable = false
        textView.isHorizontallyResizable = false
        textView.textContainerInset = NSSize(width: CardStyle.padX, height: CardStyle.padY)
        textView.font = CardStyle.bodyFont
        textView.textColor = .labelColor
        textView.typingAttributes = CardStyle.editorAttributes
        textView.isContinuousSpellCheckingEnabled = true
        textView.focusRingType = .none
        textView.usesFindBar = false
        textView.insertionPointColor = .controlAccentColor
        addSubview(textView)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }

    /// La vista de lectura compacta líneas vacías y oculta marcas de formato.
    /// Busca primero el párrafo pulsado y después la posición dentro del editor.
    func insertionIndex(at point: CGPoint, in layout: CardLayout) -> Int {
        let y = point.y - CardStyle.padY
        guard let para = layout.paras.last(where: { $0.y <= y }) ?? layout.paras.first,
              let manager = textView.layoutManager else { return 0 }
        let range = para.sourceRange
        guard range.length > 0 else { return range.location }
        let glyph = manager.glyphIndexForCharacter(at: range.location)
        let line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let localY = textView.textContainerOrigin.y + line.minY + max(0, y - para.y)
        let index = textView.characterIndexForInsertion(at: CGPoint(x: point.x, y: localY))
        return min(NSMaxRange(range), max(range.location, index))
    }

    var caretRect: CGRect? {
        guard let manager = textView.layoutManager, let container = textView.textContainer else { return nil }
        let selection = textView.selectedRange()
        guard selection.location != NSNotFound, selection.length == 0 else { return nil }
        manager.ensureLayout(for: container)
        let glyphs = manager.glyphRange(forCharacterRange: selection, actualCharacterRange: nil)
        let rect = manager.boundingRect(forGlyphRange: glyphs, in: container)
        let origin = textView.textContainerOrigin
        return rect.offsetBy(dx: origin.x, dy: origin.y)
    }
}

extension CanvasView: NSTextViewDelegate, NSTextFieldDelegate {
    // MARK: Editar el texto de una tarjeta

    func beginEditing(_ id: String, at point: CGPoint? = nil, group: String? = nil, isNew: Bool = false) {
        guard let model, let card = model.cards[id], card.kind == "text" else { return }
        if session != nil {
            endEditing()
        }
        if labelArrow != nil {
            endLabelEdit(commit: true)
        }
        select(id)
        let host = editorHost ?? makeEditorHost()
        session = EditSession(cardId: id, group: group ?? newGroup(), isNew: isNew)
        editorUndo = UndoManager()
        let textView = host.textView
        textView.string = card.text
        host.style.apply(to: textView.textStorage, wholeDocument: true)
        textView.typingAttributes = CardStyle.editorAttributes
        if host.superview == nil {
            addSubview(host)
        }
        layoutEditor()
        if isNew { ensureVisible(model.rect(id) ?? .null) }
        window?.makeFirstResponder(textView)
        let index = point.map {
            host.insertionIndex(at: CGPoint(x: $0.x - card.x, y: $0.y - card.y), in: layout(for: card))
        } ?? textView.string.utf16.count
        textView.setSelectedRange(NSRange(location: index, length: 0))
        revealCaret()
        needsDisplay = true
    }

    private func revealCaret() {
        guard let host = editorHost, let rect = host.caretRect else { return }
        let caret = host.textView.convert(rect, to: self)
        if !bounds.contains(caret) {
            ensureVisible(worldRect(caret))
        }
    }

    private func makeEditorHost() -> EditorHost {
        let host = EditorHost()
        host.textView.delegate = self
        editorHost = host
        return host
    }

    func endEditing() {
        guard let current = session, let host = editorHost else { return }
        let textView = host.textView
        if textView.hasMarkedText() {
            textView.unmarkText()
        }
        let text = textView.string
        if let model, model.cards[current.cardId] != nil, model.cards[current.cardId]?.text != text {
            perform(.setText(id: current.cardId, text: text), group: current.group)
        }
        session = nil
        if window?.firstResponder === textView {
            window?.makeFirstResponder(self)
        }
        host.removeFromSuperview()
        if current.isNew, CardLayout.isBlank(text), model?.cards[current.cardId] != nil {
            // Una idea nueva que se quedó vacía (o solo con una casilla o viñeta sin
            // texto) no deja rastro (ni paso de deshacer).
            perform(.delete(ids: [current.cardId]), group: current.group)
            select(nil)
        } else {
            fitHeights([current.cardId])
        }
        needsDisplay = true
    }

    func layoutEditor() {
        guard let current = session, let host = editorHost, let card = model?.cards[current.cardId] else { return }
        let world = CGRect(x: card.x, y: card.y, width: card.width, height: card.height)
        host.frame = viewRect(world)
        host.bounds = CGRect(origin: .zero, size: world.size)
        host.textView.frame = CGRect(origin: .zero, size: world.size)
        host.textView.textContainer?.size = NSSize(width: max(10, world.width - 2 * CardStyle.padX),
                                                   height: CGFloat.greatestFiniteMagnitude)
    }

    private func editorNeededHeight() -> CGFloat {
        guard let textView = editorHost?.textView, let manager = textView.layoutManager,
              let container = textView.textContainer else { return CardStyle.minHeight }
        manager.ensureLayout(for: container)
        let used = manager.usedRect(for: container).height
        return max(CardStyle.minHeight, ceil(used + 2 * CardStyle.padY))
    }

    func textDidChange(_ notification: Notification) {
        guard let current = session, let textView = editorHost?.textView,
              notification.object as? NSTextView === textView, let model else { return }
        if textView.hasMarkedText() {
            return // a medio escribir un acento: se guarda al completarlo
        }
        editorHost?.style.apply(to: textView.textStorage)
        let text = textView.string
        if model.cards[current.cardId]?.text != text {
            perform(.setText(id: current.cardId, text: text), group: current.group)
        }
        let height = editorNeededHeight()
        if let card = model.cards[current.cardId], abs(card.height - height) >= 1,
           let delta = try? bridge.core.fitHeights(board: model.id, fits: [HeightFit(id: current.cardId, height: height)]) {
            model.apply(delta)
            bridge.scheduleSave()
            layoutEditor()
            needsDisplay = true
        }
        revealCaret()
    }

    func undoManager(for view: NSTextView) -> UndoManager? {
        view === editorHost?.textView ? editorUndo : nil
    }

    func textView(_ textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard textView === editorHost?.textView, let current = session else { return false }
        switch commandSelector {
        case #selector(NSResponder.cancelOperation(_:)), #selector(NSTextView.complete(_:)):
            endEditing()
            return true
        case #selector(NSResponder.insertTab(_:)):
            // Tab: termina y crea una idea conectada a esta.
            endEditing()
            if model?.cards[current.cardId] != nil {
                select(current.cardId)
                addChild()
            }
            return true
        case #selector(NSResponder.insertBacktab(_:)):
            endEditing()
            if model?.cards[current.cardId] != nil {
                select(current.cardId)
                addSibling()
            }
            return true
        case #selector(NSResponder.insertNewline(_:)):
            if NSApp.currentEvent?.modifierFlags.contains(.command) == true {
                endEditing()
                return true
            }
            return continueList(textView)
        default:
            return false
        }
    }

    /// ↩ en una viñeta o casilla empieza otra igual; en una vacía, la quita.
    private func continueList(_ textView: NSTextView) -> Bool {
        let ns = textView.string as NSString
        let selection = textView.selectedRange()
        guard selection.length == 0 else { return false }
        let lineStart = ns.lineRange(for: NSRange(location: selection.location, length: 0)).location
        let before = ns.substring(with: NSRange(location: lineStart, length: selection.location - lineStart))
        let indent = String(before.prefix { $0 == " " || $0 == "\t" })
        let rest = String(before.dropFirst(indent.count))
        let markers = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "- ", "* ", "+ ", "• "]
        guard let marker = markers.first(where: { rest.hasPrefix($0) }) else { return false }
        if rest == marker {
            textView.insertText("", replacementRange: NSRange(location: lineStart, length: selection.location - lineStart))
            return true
        }
        let next = marker.contains("[") ? "- [ ] " : marker
        textView.insertText("\n" + indent + next, replacementRange: selection)
        return true
    }

    // MARK: Casillas (⇧⌘L)

    /// ⇧⌘L, como en Notas: casillas en las líneas que se escriben, en las tarjetas
    /// elegidas o, si no hay ninguna, en una idea nueva.
    func toggleChecklist() {
        if session != nil {
            toggleChecklistInEditor()
            return
        }
        guard let model else { return }
        let ids = selectedCards.filter { model.cards[$0]?.kind == "text" }.sorted()
        guard !ids.isEmpty else {
            newCardAtCenter()
            if session != nil {
                toggleChecklistInEditor()
            }
            return
        }
        // Si ya son todas casillas, se quitan; si no, se ponen en todas las líneas.
        let allLines = ids.flatMap { (model.cards[$0]?.text ?? "").components(separatedBy: "\n") }
        let on = !CardLayout.isChecklist(allLines)
        let group = newGroup()
        for id in ids {
            guard let text = model.cards[id]?.text else { continue }
            let changed = CardLayout.setChecklist(text.components(separatedBy: "\n"), on: on).joined(separator: "\n")
            if changed != text {
                perform(.setText(id: id, text: changed), group: group)
            }
        }
    }

    /// Casillas en las líneas del cursor o de la selección, con su paso de deshacer.
    private func toggleChecklistInEditor() {
        guard let textView = editorHost?.textView, !textView.hasMarkedText() else { return }
        let ns = textView.string as NSString
        let selection = textView.selectedRange()
        var range = ns.lineRange(for: selection)
        var block = ns.substring(with: range)
        if block.hasSuffix("\n") {
            block.removeLast()
            range.length -= 1
        }
        let lines = block.components(separatedBy: "\n")
        let changed = CardLayout.setChecklist(lines, on: !CardLayout.isChecklist(lines)).joined(separator: "\n")
        guard changed != block, textView.shouldChangeText(in: range, replacementString: changed) else { return }
        textView.textStorage?.replaceCharacters(in: range, with: changed)
        textView.didChangeText()
        let length = (changed as NSString).length
        if selection.length == 0, lines.count == 1 {
            // El cursor sigue junto a la misma letra.
            let fromEnd = NSMaxRange(range) - selection.location
            textView.setSelectedRange(NSRange(location: max(range.location, range.location + length - fromEnd), length: 0))
        } else {
            textView.setSelectedRange(NSRange(location: range.location, length: length))
        }
    }

    // MARK: Etiqueta de una flecha

    func beginLabelEdit(_ id: String) {
        guard let arrow = model?.arrows[id] else { return }
        if session != nil {
            endEditing()
        }
        let field = labelField ?? makeLabelField()
        labelArrow = id
        selectedCards = []
        selectedArrows = [id]
        field.stringValue = arrow.label ?? ""
        if field.superview == nil {
            addSubview(field)
        }
        layoutLabelField()
        window?.makeFirstResponder(field)
        field.currentEditor()?.selectAll(nil)
        needsDisplay = true
    }

    private func makeLabelField() -> NSTextField {
        let field = NSTextField(string: "")
        field.font = CanvasView.labelFont
        field.alignment = .center
        field.bezelStyle = .roundedBezel
        field.placeholderString = "Etiqueta"
        field.focusRingType = .none
        field.delegate = self
        labelField = field
        return field
    }

    func layoutLabelField() {
        guard let id = labelArrow, let field = labelField, let arrow = model?.arrows[id], let curve = curve(for: arrow) else { return }
        let mid = toView(curve.point(0.5))
        field.frame = CGRect(x: mid.x - 90, y: mid.y - 12, width: 180, height: 24)
    }

    func endLabelEdit(commit: Bool) {
        guard let id = labelArrow, let field = labelField else { return }
        labelArrow = nil
        let text = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        if window?.firstResponder === field.currentEditor() {
            window?.makeFirstResponder(self)
        }
        field.removeFromSuperview()
        if commit, model?.arrows[id]?.label ?? "" != text {
            perform(.setLabel(id: id, label: text.isEmpty ? nil : text))
        }
        needsDisplay = true
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        if notification.object as? NSTextField === labelField, labelArrow != nil {
            endLabelEdit(commit: true)
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard control === labelField, commandSelector == #selector(NSResponder.cancelOperation(_:)) else { return false }
        endLabelEdit(commit: false)
        return true
    }
}
