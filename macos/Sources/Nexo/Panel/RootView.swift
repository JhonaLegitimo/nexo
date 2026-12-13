import AppKit

/// Contenido del panel: barra lateral, barra superior, lienzo y avisos.
final class RootView: NSView {
    static let sidebarWidth: CGFloat = 220
    static let barHeight: CGFloat = 38

    let topBar: TopBar
    let sidebar: SidebarView
    let canvas: CanvasView
    let banner = BannerView()
    private(set) var sidebarVisible = true

    init(controller: PanelController, bridge: CoreBridge) {
        topBar = TopBar(controller: controller)
        sidebar = SidebarView(controller: controller)
        canvas = CanvasView(bridge: bridge)
        super.init(frame: NSRect(x: 0, y: 0, width: 920, height: 620))
        canvas.controller = controller
        addSubview(canvas)
        addSubview(sidebar)
        addSubview(topBar)
        addSubview(banner)
        banner.isHidden = true
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }

    func setSidebarVisible(_ visible: Bool) {
        sidebarVisible = visible
        sidebar.isHidden = !visible
        topBar.sidebarShown = visible
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let b = bounds
        let side = sidebarVisible ? RootView.sidebarWidth : 0
        sidebar.frame = NSRect(x: 0, y: 0, width: RootView.sidebarWidth, height: b.height)
        topBar.frame = NSRect(x: side, y: 0, width: b.width - side, height: RootView.barHeight)
        canvas.frame = NSRect(x: side, y: RootView.barHeight, width: b.width - side,
                              height: max(0, b.height - RootView.barHeight))
        banner.place(in: canvas.frame)
    }
}

/// Barra superior: lateral, título, Ordenar, nueva idea, fijar y más opciones.
final class TopBar: NSView {
    private weak var controller: PanelController?
    private let sidebarButton = NSButton()
    private let titleLabel = NSTextField(labelWithString: "")
    private let arrangeButton = NSButton()
    private let addButton = NSButton()
    private let pinButton = NSButton()
    private let moreButton = NSButton()

    var sidebarShown = true {
        didSet { needsLayout = true }
    }

    var title: String {
        get { titleLabel.stringValue }
        set { titleLabel.stringValue = newValue }
    }

    init(controller: PanelController) {
        self.controller = controller
        super.init(frame: .zero)
        clipsToBounds = true
        configure(sidebarButton, symbol: "sidebar.left", tip: "Mostrar u ocultar la lista de tableros (⌃⌘S)",
                  action: #selector(toggleSidebar))
        configure(addButton, symbol: "plus", tip: "Nueva idea (⌘N)", action: #selector(addCard))
        configure(pinButton, symbol: "pin", tip: "Mantener encima de las demás ventanas", action: #selector(togglePin))
        configure(moreButton, symbol: "ellipsis.circle", tip: "Más opciones", action: #selector(showMore))
        configure(arrangeButton, symbol: "arrow.triangle.branch", tip: "Ordenar las tarjetas siguiendo las flechas (⇧⌘O)",
                  action: #selector(arrange))
        arrangeButton.title = "Ordenar"
        arrangeButton.imagePosition = .imageLeading
        arrangeButton.font = .systemFont(ofSize: 12, weight: .medium)
        titleLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.textColor = .labelColor
        addSubview(titleLabel)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { true }

    private func configure(_ button: NSButton, symbol name: String, tip: String, action: Selector) {
        button.image = symbol(name, tip, size: 14)
        button.imagePosition = .imageOnly
        button.bezelStyle = .recessed
        button.showsBorderOnlyWhileMouseInside = true
        button.setButtonType(.momentaryPushIn)
        button.toolTip = tip
        button.target = self
        button.action = action
        addSubview(button)
    }

    func setPinned(_ pinned: Bool) {
        pinButton.image = symbol(pinned ? "pin.fill" : "pin", "Mantener encima", size: 14)
        pinButton.contentTintColor = pinned ? .controlAccentColor : nil
    }

    override func layout() {
        super.layout()
        let h = bounds.height
        let size: CGFloat = 28
        let y = (h - size) / 2
        // Sin barra lateral hay que dejar sitio a los tres botones de la ventana.
        var x: CGFloat = sidebarShown ? 10 : 80
        sidebarButton.frame = NSRect(x: x, y: y, width: size, height: size)
        x += size + 8
        var right = bounds.width - 10
        for button in [moreButton, pinButton, addButton] {
            right -= size
            button.frame = NSRect(x: right, y: y, width: size, height: size)
            right -= 4
        }
        let arrangeWidth = arrangeButton.fittingSize.width + 6
        right -= arrangeWidth
        arrangeButton.frame = NSRect(x: right, y: y, width: arrangeWidth, height: size)
        let labelHeight = titleLabel.fittingSize.height
        titleLabel.frame = NSRect(x: x, y: (h - labelHeight) / 2, width: max(0, right - x - 8), height: labelHeight)
    }

    override func draw(_ dirtyRect: NSRect) {
        // Desde macOS 14 el dirtyRect puede salirse de la vista: pintar solo bounds.
        NSColor.windowBackgroundColor.setFill()
        bounds.intersection(dirtyRect).fill()
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: bounds.height - 1, width: bounds.width, height: 1).fill()
    }

    @objc private func toggleSidebar() { controller?.toggleSidebar() }
    @objc private func addCard() { controller?.canvas?.newCardAtCenter() }
    @objc private func togglePin() { controller?.toggleAlwaysOnTop() }
    @objc private func arrange() { controller?.canvas?.arrange() }

    @objc private func showMore() {
        guard let controller else { return }
        let menu = controller.moreMenu()
        menu.popUp(positioning: nil, at: NSPoint(x: moreButton.frame.minX, y: moreButton.frame.maxY + 4), in: self)
    }
}

/// Aviso discreto en la parte de abajo del lienzo.
final class BannerView: NSView {
    private let label = NSTextField(wrappingLabelWithString: "")
    private let actionButton = NSButton(title: "", target: nil, action: nil)
    private let closeButton = NSButton()
    private var action: (() -> Void)?
    private var timer: Timer?
    private var area: CGRect = .zero

    init() {
        super.init(frame: .zero)
        label.font = .systemFont(ofSize: 12)
        label.textColor = .labelColor
        label.maximumNumberOfLines = 3
        addSubview(label)
        actionButton.bezelStyle = .rounded
        actionButton.controlSize = .small
        actionButton.font = .systemFont(ofSize: 11)
        actionButton.target = self
        actionButton.action = #selector(runAction)
        addSubview(actionButton)
        closeButton.image = symbol("xmark", "Cerrar aviso", size: 9, weight: .bold)
        closeButton.isBordered = false
        closeButton.target = self
        closeButton.action = #selector(dismiss)
        addSubview(closeButton)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }

    /// `lines`: líneas como máximo; 0 las muestra todas (la ayuda de atajos).
    func show(_ text: String, actionTitle: String? = nil, action: (() -> Void)? = nil, seconds: TimeInterval = 9,
              lines: Int = 3) {
        label.stringValue = text
        label.maximumNumberOfLines = lines
        self.action = action
        actionButton.title = actionTitle ?? ""
        actionButton.isHidden = actionTitle == nil
        isHidden = false
        place(in: area)
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak self] _ in
            self?.dismiss()
        }
    }

    @objc func dismiss() {
        timer?.invalidate()
        timer = nil
        isHidden = true
    }

    @objc private func runAction() {
        let action = self.action
        dismiss()
        action?()
    }

    func place(in area: CGRect) {
        self.area = area
        guard !isHidden, area.width > 40 else { return }
        let width = min(520, area.width - 32)
        let buttonWidth = actionButton.isHidden ? 0 : actionButton.fittingSize.width + 8
        let labelWidth = width - 24 - 22 - buttonWidth
        label.preferredMaxLayoutWidth = labelWidth
        let fitted = label.sizeThatFits(NSSize(width: labelWidth, height: 1000)).height
        let labelHeight = min(max(16, fitted), max(16, area.height - 50))
        let height = max(36, labelHeight + 18)
        frame = NSRect(x: area.midX - width / 2, y: area.maxY - height - 16, width: width, height: height)
        label.frame = NSRect(x: 12, y: (height - labelHeight) / 2, width: labelWidth, height: labelHeight)
        if !actionButton.isHidden {
            let size = actionButton.fittingSize
            actionButton.frame = NSRect(x: 12 + labelWidth + 4, y: (height - size.height) / 2,
                                        width: buttonWidth - 4, height: size.height)
        }
        closeButton.frame = NSRect(x: width - 26, y: (height - 18) / 2, width: 18, height: 18)
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 10, yRadius: 10)
        NSColor.windowBackgroundColor.setFill()
        path.fill()
        NSColor.separatorColor.setStroke()
        path.lineWidth = 1
        path.stroke()
    }
}
