import AppKit

/// Contenido del panel: fondo, barra lateral, barra superior, lienzo y avisos.
final class RootView: NSView {
    static let sidebarWidth: CGFloat = 220
    /// Lo mismo que la barra de herramientas «unified» de la ventana: así los
    /// botones de Nexo quedan a la altura de los de cerrar, minimizar y ampliar.
    static let barHeight: CGFloat = 52

    let backdrop = BackdropView()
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
        addSubview(backdrop)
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
        canvas.fadesLeadingEdge = visible
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let b = bounds
        let side = sidebarVisible ? RootView.sidebarWidth : 0
        backdrop.frame = b
        sidebar.frame = NSRect(x: 0, y: 0, width: RootView.sidebarWidth, height: b.height)
        // El verde del fondo va solo detrás del cristal de la barra lateral.
        backdrop.sidebarRect = sidebarVisible ? sidebar.glassRect.map { sidebar.convert($0, to: backdrop) } : nil
        topBar.frame = NSRect(x: side, y: 0, width: b.width - side, height: RootView.barHeight)
        canvas.frame = NSRect(x: side, y: RootView.barHeight, width: b.width - side,
                              height: max(0, b.height - RootView.barHeight))
        banner.place(in: canvas.frame)
    }
}

/// Barra superior, transparente sobre el fondo: lateral, título, Ordenar,
/// nueva idea, fijar y más opciones, en botones de cristal.
final class TopBar: NSView {
    private weak var controller: PanelController?
    private let sidebarButton = NSButton()
    private let titleLabel = NSTextField(labelWithString: "")
    private let arrangeButton = NSButton()
    private let addButton = NSButton()
    private let pinButton = NSButton()
    private let moreButton = NSButton()

    /// Alto de los botones redondos (y de la cápsula «Ordenar»).
    private static let buttonSize: CGFloat = 34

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
        configure(moreButton, symbol: "ellipsis", tip: "Más opciones", action: #selector(showMore))
        configure(arrangeButton, symbol: "arrow.triangle.branch", tip: "Ordenar las tarjetas siguiendo las flechas (⇧⌘O)",
                  action: #selector(arrange))
        arrangeButton.title = "Ordenar"
        arrangeButton.imagePosition = .imageLeading
        arrangeButton.font = .systemFont(ofSize: 13, weight: .medium)
        for button in [sidebarButton, arrangeButton, pinButton, moreButton] {
            button.applyGlassStyle()
        }
        // «Nueva idea» es la acción principal: cristal teñido de verde.
        addButton.applyGlassStyle(tint: Theme.green)
        titleLabel.font = .systemFont(ofSize: 15, weight: .semibold)
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.textColor = .labelColor
        addSubview(titleLabel)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) no se usa")
    }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { true }

    // Sin menú contextual: la barra de herramientas vacía de la ventana no debe ofrecer ocultarse.
    override func rightMouseDown(with event: NSEvent) {}

    private func configure(_ button: NSButton, symbol name: String, tip: String, action: Selector) {
        button.image = symbol(name, tip, size: 15, weight: .medium)
        button.imagePosition = .imageOnly
        // Antes de macOS 26 (sin cristal): el borde aparece al pasar el ratón.
        button.bezelStyle = .recessed
        button.showsBorderOnlyWhileMouseInside = true
        button.setButtonType(.momentaryPushIn)
        button.toolTip = tip
        button.target = self
        button.action = action
        addSubview(button)
    }

    func setPinned(_ pinned: Bool) {
        pinButton.image = symbol(pinned ? "pin.fill" : "pin", "Mantener encima", size: 15, weight: .medium)
        pinButton.contentTintColor = pinned ? .controlAccentColor : nil
    }

    /// Sin barra lateral, el primer botón va después de los de la ventana.
    private var leadingInset: CGFloat {
        guard !sidebarShown else { return 10 }
        if let zoom = window?.standardWindowButton(.zoomButton), let host = zoom.superview {
            let frame = convert(host.convert(zoom.frame, to: nil), from: nil)
            return frame.maxX + 14
        }
        return 92
    }

    override func layout() {
        super.layout()
        let h = bounds.height
        let size = TopBar.buttonSize
        let y = (h - size) / 2
        var x = leadingInset
        sidebarButton.frame = NSRect(x: x, y: y, width: size, height: size)
        x += size + 10
        var right = bounds.width - 12
        for button in [moreButton, pinButton, addButton] {
            right -= size
            button.frame = NSRect(x: right, y: y, width: size, height: size)
            right -= 8
        }
        let arrangeWidth = ceil(arrangeButton.fittingSize.width) + 16
        right -= arrangeWidth
        arrangeButton.frame = NSRect(x: right, y: y, width: arrangeWidth, height: size)
        let labelHeight = titleLabel.fittingSize.height
        titleLabel.frame = NSRect(x: x, y: (h - labelHeight) / 2, width: max(0, right - x - 12), height: labelHeight)
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        needsLayout = true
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

/// Aviso discreto en la parte de abajo del lienzo, sobre un panel de cristal.
final class BannerView: NSView {
    private let content = FlippedView()
    /// El cristal (macOS 26 o posterior). Sin él, el fondo se pinta en `draw`.
    private var glass: NSView?
    private let label = NSTextField(wrappingLabelWithString: "")
    private let actionButton = NSButton(title: "", target: nil, action: nil)
    private let closeButton = NSButton()
    private var action: (() -> Void)?
    private var timer: Timer?
    private var area: CGRect = .zero

    init() {
        super.init(frame: .zero)
        if #available(macOS 26.0, *) {
            let glass = NSGlassEffectView()
            glass.cornerRadius = 16
            glass.contentView = content
            addSubview(glass)
            self.glass = glass
        } else {
            addSubview(content)
        }
        label.font = .systemFont(ofSize: 12)
        label.textColor = .labelColor
        label.maximumNumberOfLines = 3
        content.addSubview(label)
        actionButton.bezelStyle = .rounded
        actionButton.controlSize = .small
        actionButton.font = .systemFont(ofSize: 11, weight: .medium)
        actionButton.target = self
        actionButton.action = #selector(runAction)
        actionButton.applyGlassStyle()
        content.addSubview(actionButton)
        closeButton.image = symbol("xmark", "Cerrar aviso", size: 9, weight: .bold)
        closeButton.imagePosition = .imageOnly
        closeButton.controlSize = .small
        closeButton.target = self
        closeButton.action = #selector(dismiss)
        if glass != nil {
            closeButton.applyGlassStyle()
        } else {
            closeButton.isBordered = false
        }
        content.addSubview(closeButton)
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
        let width = min(540, area.width - 32)
        let close: CGFloat = 22
        let buttonWidth = actionButton.isHidden ? 0 : ceil(actionButton.fittingSize.width) + 14
        let labelWidth = width - 16 - close - 12 - buttonWidth
        label.preferredMaxLayoutWidth = labelWidth
        let fitted = label.sizeThatFits(NSSize(width: labelWidth, height: 1000)).height
        let labelHeight = min(max(16, fitted), max(16, area.height - 50))
        let height = max(44, labelHeight + 24)
        frame = NSRect(x: area.midX - width / 2, y: area.maxY - height - 16, width: width, height: height)
        glass?.frame = bounds
        content.frame = glass?.bounds ?? bounds
        label.frame = NSRect(x: 16, y: (height - labelHeight) / 2, width: labelWidth, height: labelHeight)
        if !actionButton.isHidden {
            let buttonHeight = max(24, actionButton.fittingSize.height)
            actionButton.frame = NSRect(x: 16 + labelWidth + 6, y: (height - buttonHeight) / 2,
                                        width: buttonWidth - 6, height: buttonHeight)
        }
        closeButton.frame = NSRect(x: width - close - 10, y: (height - close) / 2, width: close, height: close)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard glass == nil else { return }
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 12, yRadius: 12)
        NSColor.windowBackgroundColor.setFill()
        path.fill()
        NSColor.separatorColor.setStroke()
        path.lineWidth = 1
        path.stroke()
    }
}
