import AppKit

/// Lista de tableros y búsqueda en todos ellos (sin acentos ni mayúsculas).
final class SidebarView: NSView, NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate, NSMenuDelegate {
    private weak var controller: PanelController?
    /// Desde macOS 26 la lista flota en un panel de cristal (BackdropView pinta el verde detrás),
    /// separado de los bordes de la ventana. Antes es la barra lateral de siempre.
    private let background: NSView
    private let floating: Bool
    private let content = SidebarContent()
    private let search = NSSearchField()
    private let scroll = NSScrollView()
    private let table = NSTableView()
    private let addButton = NSButton()
    private var boards: [BoardInfo] = []
    private var hits: [SearchHit] = []
    private(set) var query = ""
    private enum SearchAction { case selectFirst, openFirst }
    private var searchAction: SearchAction?
    private var awaitingHits = false
    private var suppressSelection = false
    private var renaming: String?

    var currentBoard: String? {
        didSet { syncSelection() }
    }

    private var searching: Bool { !query.isEmpty }

    /// Margen del panel flotante con los bordes de la ventana.
    static let margin: CGFloat = 8

    init(controller: PanelController) {
        self.controller = controller
        if #available(macOS 26.0, *) {
            let glass = NSGlassEffectView()
            glass.cornerRadius = Theme.panelRadius
            glass.contentView = content
            background = glass
            floating = true
        } else {
            let effect = NSVisualEffectView()
            effect.material = .sidebar
            effect.blendingMode = .behindWindow
            effect.state = .active
            effect.addSubview(content)
            background = effect
            floating = false
        }
        super.init(frame: .zero)
        addSubview(background)

        search.placeholderString = "Buscar en todo"
        search.delegate = self
        search.sendsSearchStringImmediately = true
        search.focusRingType = .none
        content.addSubview(search)

        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("main"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.style = .sourceList
        table.rowSizeStyle = .custom
        table.backgroundColor = .clear
        table.intercellSpacing = NSSize(width: 0, height: 2)
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(doubleClicked)
        let menu = NSMenu()
        menu.delegate = self
        table.menu = menu
        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        content.addSubview(scroll)

        addButton.title = "Nuevo tablero"
        addButton.image = symbol("plus", "Nuevo tablero", size: 12, weight: .medium)
        addButton.imagePosition = .imageLeading
        addButton.bezelStyle = .recessed
        addButton.showsBorderOnlyWhileMouseInside = true
        addButton.font = .systemFont(ofSize: 12, weight: .medium)
        addButton.toolTip = "Nuevo tablero (⇧⌘N)"
        addButton.target = self
        addButton.action = #selector(addBoard)
        if floating {
            addButton.applyGlassStyle()
        } else {
            addButton.contentTintColor = .secondaryLabelColor
        }
        content.addSubview(addButton)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { true }

    /// El panel de cristal, en coordenadas de esta vista: flota con margen arriba,
    /// abajo y a la izquierda; a su derecha empieza el lienzo. Nil sin cristal.
    var glassRect: NSRect? {
        guard floating else { return nil }
        let m = SidebarView.margin
        return NSRect(x: m, y: m, width: bounds.width - m, height: max(0, bounds.height - 2 * m))
    }

    override func layout() {
        super.layout()
        background.frame = glassRect ?? bounds
        content.frame = background.bounds
        let c = content.bounds
        // Arriba queda sitio para los botones de la ventana.
        search.frame = NSRect(x: 10, y: RootView.barHeight - background.frame.minY + 2, width: c.width - 20, height: 28)
        let bottom: CGFloat = 46
        scroll.frame = NSRect(x: 0, y: search.frame.maxY + 8, width: c.width,
                              height: max(0, c.height - search.frame.maxY - 8 - bottom))
        let addWidth = ceil(addButton.fittingSize.width) + (floating ? 16 : 8)
        addButton.frame = NSRect(x: 10, y: c.height - bottom + 8, width: addWidth, height: 30)
        table.sizeLastColumnToFit()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        needsLayout = true
    }

    // MARK: Datos

    func setBoards(_ list: [BoardInfo]) {
        boards = list
        if searching {
            runSearch()
        } else {
            reload()
        }
    }

    private func reload() {
        suppressSelection = true
        table.reloadData()
        suppressSelection = false
        syncSelection()
    }

    private func syncSelection() {
        guard !searching else { return }
        suppressSelection = true
        if let currentBoard, let row = boards.firstIndex(where: { $0.id == currentBoard }) {
            table.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
            table.scrollRowToVisible(row)
        } else {
            table.deselectAll(nil)
        }
        suppressSelection = false
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        searching ? hits.count : boards.count
    }

    func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
        searching ? 50 : 40
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let id = NSUserInterfaceItemIdentifier("cell")
        let cell = tableView.makeView(withIdentifier: id, owner: self) as? BoardCell ?? BoardCell(identifier: id)
        cell.title.delegate = self
        if searching {
            let hit = hits[row]
            cell.snippet.attributedStringValue = highlighted(hit)
            cell.detail.stringValue = hit.card == nil ? "Tablero" : hit.boardTitle
        } else {
            let board = boards[row]
            cell.title.stringValue = board.title
            cell.detail.stringValue = ShortDate.string(ms: board.modifiedMs)
        }
        cell.showsSnippet = searching
        cell.title.isEditable = false
        return cell
    }

    private func highlighted(_ hit: SearchHit) -> NSAttributedString {
        let text = NSMutableAttributedString(string: hit.snippet, attributes: [
            .font: NSFont.systemFont(ofSize: 12.5),
            .foregroundColor: NSColor.labelColor,
        ])
        let range = NSRange(location: Int(hit.matchStart), length: Int(hit.matchLen))
        if range.location >= 0, NSMaxRange(range) <= text.length, range.length > 0 {
            text.addAttribute(.font, value: NSFont.systemFont(ofSize: 12.5, weight: .bold), range: range)
            text.addAttribute(.backgroundColor, value: NSColor.systemYellow.withAlphaComponent(0.35), range: range)
        }
        return text
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !suppressSelection else { return }
        let row = table.selectedRow
        guard row >= 0 else { return }
        if searching {
            guard row < hits.count else { return }
            let hit = hits[row]
            controller?.open(board: hit.board, focusCard: hit.card)
        } else {
            guard row < boards.count else { return }
            controller?.open(board: boards[row].id)
        }
    }

    // MARK: Búsqueda

    func focusSearch() {
        window?.makeFirstResponder(search)
        search.currentEditor()?.selectAll(nil)
    }

    func restoreSearch(_ text: String) {
        guard !text.isEmpty else { return }
        search.stringValue = text
        query = text
        runSearch(immediately: true)
    }

    func clearSearch() {
        guard !query.isEmpty || !search.stringValue.isEmpty else { return }
        cancelSearch()
        search.stringValue = ""
        query = ""
        hits = []
        reload()
    }

    func controlTextDidChange(_ notification: Notification) {
        guard notification.object as? NSSearchField === search else { return }
        query = search.stringValue.trimmingCharacters(in: .whitespaces)
        if searching {
            runSearch()
        } else {
            cancelSearch()
            hits = []
            reload()
        }
    }

    func cancelSearch() {
        controller?.bridge.cancelSearch()
        awaitingHits = false
        searchAction = nil
    }

    private func runSearch(immediately: Bool = false) {
        guard let controller else { return }
        awaitingHits = true
        searchAction = nil
        displayHits([])
        controller.bridge.search(query, immediately: immediately) { [weak self] hits in
            guard let self else { return }
            self.awaitingHits = false
            self.displayHits(hits)
            if let action = self.searchAction, self.search.currentEditor() != nil {
                self.performSearchAction(action)
            }
            self.searchAction = nil
        }
    }

    private func displayHits(_ results: [SearchHit]) {
        hits = results
        suppressSelection = true
        table.reloadData()
        table.deselectAll(nil)
        suppressSelection = false
    }

    private func performSearchAction(_ action: SearchAction) {
        // Si llega ↩ o ↓ durante la búsqueda, espera a los resultados de esta consulta.
        if awaitingHits {
            searchAction = action
            return
        }
        switch action {
        case .selectFirst:
            if table.numberOfRows > 0 {
                window?.makeFirstResponder(table)
                table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
            }
        case .openFirst:
            if searching, let first = hits.first {
                controller?.open(board: first.board, focusCard: first.card)
                controller?.focusCanvas()
            }
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if control === search {
            switch commandSelector {
            case #selector(NSResponder.moveDown(_:)):
                performSearchAction(.selectFirst)
                return true
            case #selector(NSResponder.insertNewline(_:)):
                performSearchAction(.openFirst)
                return true
            case #selector(NSResponder.cancelOperation(_:)):
                if search.stringValue.isEmpty {
                    controller?.focusCanvas()
                } else {
                    clearSearch()
                }
                return true
            default:
                return false
            }
        }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)), renaming != nil {
            renaming = nil
            (control as? NSTextField)?.isEditable = false
            controller?.focusCanvas()
            reload()
            return true
        }
        return false
    }

    // MARK: Renombrar, crear, borrar

    @objc private func addBoard() {
        controller?.createBoard()
    }

    @objc private func doubleClicked() {
        let row = table.clickedRow
        guard !searching, row >= 0, row < boards.count else { return }
        beginRename(boards[row].id)
    }

    func beginRename(_ id: String) {
        guard !searching, let row = boards.firstIndex(where: { $0.id == id }) else { return }
        table.scrollRowToVisible(row)
        guard let cell = table.view(atColumn: 0, row: row, makeIfNecessary: true) as? BoardCell else { return }
        renaming = id
        cell.title.isEditable = true
        cell.title.isSelectable = true
        window?.makeFirstResponder(cell.title)
        cell.title.currentEditor()?.selectAll(nil)
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        guard let field = notification.object as? NSTextField, field !== search, let id = renaming else { return }
        renaming = nil
        field.isEditable = false
        controller?.renameBoard(id, to: field.stringValue)
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let row = table.clickedRow
        guard !searching, row >= 0, row < boards.count else { return }
        let id = boards[row].id
        menu.addItem(ActionItem("Renombrar", modifiers: []) { [weak self] in self?.beginRename(id) })
        menu.addItem(ActionItem("Mostrar en Finder", modifiers: []) { [weak self] in self?.controller?.revealInFinder(id) })
        menu.addItem(.separator())
        menu.addItem(ActionItem("Mover a la papelera", modifiers: []) { [weak self] in self?.controller?.trashBoard(id) })
    }
}

/// Contenido de la barra lateral. Arriba, junto a los botones de la ventana,
/// arrastrar mueve la ventana, como en la barra de título.
private final class SidebarContent: FlippedView {
    override var mouseDownCanMoveWindow: Bool { true }
}

/// Celda de dos líneas: título y detalle.
final class BoardCell: NSTableCellView {
    let title = NSTextField(labelWithString: "")
    let detail = NSTextField(labelWithString: "")
    /// Fragmento resaltado de un resultado. Va aparte de `textField`, porque
    /// la lista lateral reconfigura ese campo y borraría el resaltado.
    let snippet = NSTextField(labelWithString: "")

    var showsSnippet = false {
        didSet {
            snippet.isHidden = !showsSnippet
            title.isHidden = showsSnippet
            needsLayout = true
        }
    }

    init(identifier: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        self.identifier = identifier
        title.font = .systemFont(ofSize: 13)
        title.lineBreakMode = .byTruncatingTail
        title.maximumNumberOfLines = 1
        title.cell?.usesSingleLineMode = true
        detail.font = .systemFont(ofSize: 11)
        detail.textColor = .secondaryLabelColor
        detail.lineBreakMode = .byTruncatingTail
        snippet.lineBreakMode = .byTruncatingTail
        snippet.maximumNumberOfLines = 1
        snippet.cell?.usesSingleLineMode = true
        snippet.isHidden = true
        addSubview(title)
        addSubview(detail)
        addSubview(snippet)
        textField = title
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override func layout() {
        super.layout()
        let b = bounds
        let titleHeight = ceil(title.fittingSize.height)
        let detailHeight = ceil(detail.fittingSize.height)
        let total = titleHeight + detailHeight
        let top = (b.height - total) / 2
        title.frame = NSRect(x: 8, y: b.height - top - titleHeight, width: b.width - 14, height: titleHeight)
        snippet.frame = title.frame
        detail.frame = NSRect(x: 8, y: top, width: b.width - 14, height: detailHeight)
    }
}
