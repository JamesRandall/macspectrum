import CGtk
import Foundation

/// Help: the guides in docs/guides, shown in the app.
@MainActor
enum GuideWindow {
    private static var turnTo: ((String) -> Void)?
    static func turn(to page: String) { turnTo?(page) }

    static func make() -> Window {
        var page = "", history: [String] = []
        let list = ListBox(selection: GTK_SELECTION_BROWSE).style("navigation-sidebar"), scroller = ScrolledWindow(horizontal: GTK_POLICY_NEVER).expand(), title = WindowTitle("Guides")
        for g in Guide.pages { list.append(Box(.horizontal, spacing: 10) { Icon(icons[g.id] ?? "text-x-generic-symbolic"); Label(g.title).xalign(0).ellipsize() }.margin(horizontal: 4, vertical: 8)) }
        let back = Button(icon: "go-previous-symbolic").tooltip("Back")
        let w = Window(title: "Guides", width: 960, height: 700)
        w.minimumSize(width: 720, height: 520)
        func show(_ id: String, remember: Bool = true) {
            guard id != page, let i = Guide.pages.firstIndex(where: { $0.id == id }), let d = Guide.document(id) else { return }
            if remember, !page.isEmpty, history.last != page { history.append(page) }
            page = id
            back.isEnabled = !history.isEmpty
            w.title = Guide.pages[i].title
            title.title = Guide.pages[i].title
            list.select(i)
            scroller.child = Clamp(document(d, link), maximum: 720)
            scroller.scrollToTop()
        }
        /// Links between guides stay in the window; the rest open in the browser.
        func link(_ to: String) -> Bool {
            let id = (((to as NSString).lastPathComponent) as NSString).deletingPathExtension
            guard !to.contains("://"), Guide.pages.contains(where: { $0.id == id }) else { return false }
            MainLoop.after(0) { show(id) }
            return true
        }
        list.onSelect { if let i = $0 { show(Guide.pages[i].id) } }
        back.onClicked { if let p = history.popLast() { show(p, remember: false) } }
        back.isEnabled = false
        if Guide.pages.isEmpty { scroller.child = StatusPage(icon: "help-browser-symbolic", title: "No guide", description: "The guides weren’t found in the app.") }
        let content = ToolbarView(content: scroller).top(HeaderBar(title: title).start(back))
        w.content = NavigationSplitView(sidebar: ToolbarView(content: ScrolledWindow(list, horizontal: GTK_POLICY_NEVER)).top(HeaderBar(title: WindowTitle("Guides"))), sidebarTitle: "Guides", content: content, contentTitle: "Guide")
            .sidebarWidth(minimum: 190, maximum: 240)
        turnTo = { show($0) }
        w.onDestroy { turnTo = nil }
        if let first = Guide.pages.first { show(first.id) }
        return w
    }
    private static let icons = ["getting-started": "system-shutdown-symbolic", "machines": "computer-symbolic", "hardware": "network-wired-symbolic", "games": "view-grid-symbolic", "keyboard": "input-keyboard-symbolic",
                                "debugging": "edit-find-symbolic", "networking": "network-workgroup-symbolic", "agents": "network-server-symbolic", "vscode": "accessories-text-editor-symbolic",
                                "shortcuts": "preferences-desktop-keyboard-shortcuts-symbolic", "credits": "starred-symbolic"]

    static func document(_ blocks: [GuideBlock], _ link: @escaping @MainActor (String) -> Bool) -> Widget {
        func words(_ s: String, _ style: String? = nil) -> Label {
            let l = Label(markup: WhatsNewWindow.markup(s)).xalign(0).wrap().selectable().focusable(false).onLink(link)
            if let style { l.style(style) }
            return l
        }
        func list(_ items: [String], _ mark: (Int) -> String) -> Widget {
            Box(.vertical, spacing: 6) { for (i, t) in items.enumerated() { Box(.horizontal, spacing: 8) { Label(mark(i), style: "dim-label", "numeric").align(vertical: GTK_ALIGN_START); words(t).expand(horizontal: true) } } }
        }
        return Box(.vertical, spacing: 14) {
            for b in blocks {
                switch b {
                case .heading(let n, let t): words(t, n == 1 ? "title-1" : n == 2 ? "title-2" : "title-3").margin(top: n == 1 ? 0 : 10)
                case .paragraph(let t): words(t)
                case .bullets(let l): list(l) { _ in "•" }
                case .numbered(let l): list(l) { "\($0 + 1)." }
                case .code(let t): Label(t, style: "monospace", "guide-code").xalign(0).selectable().focusable(false)
                case .quote(let t): words(t).style("guide-quote")
                case .table(let rows): table(rows, words)
                case .image(let u, let alt): if let i = Platform.image(at: u) { ImageView(i).fit(GTK_CONTENT_FIT_SCALE_DOWN).size(height: Int32(min(640, Double(i.width)) * Double(i.height) / Double(max(1, i.width)))).accessibleLabel(alt) }
                case .rule: Separator()
                }
            }
        }.margin(horizontal: 32, vertical: 24).style("guide-page")
    }
    private static func table(_ rows: [[String]], _ words: (String, String?) -> Label) -> Widget {
        let g = Grid(rowSpacing: 8, columnSpacing: 18)
        for (y, r) in rows.enumerated() {
            for (x, t) in r.enumerated() {
                let l = words(t, y == 0 ? "heading" : nil).align(vertical: GTK_ALIGN_START)
                // (The last has the room there is.)
                if x == r.count - 1 { l.expand(horizontal: true) } else if t.count < 34 { l.wrap(false) }
                g.attach(l, column: Int32(x), row: Int32(y == 0 ? 0 : y + 1))
            }
            if y == 0 { g.attach(Separator(), column: 0, row: 1, width: Int32(max(1, r.count))) }
        }
        return Box(.vertical) { g }.style("guide-code")
    }

    /// The guides are written for a Mac: its keys, as they are here, and the few words that are different.
    nonisolated static func here(_ text: String) -> String {
        var s = text
        // (Those with Ctrl and Alt are the desktop's own, or something else's.)
        for (a, b) in [("⌥⌘T", "Alt+Shift+T"), ("⌥⌘D", "Alt+Shift+D"), ("⌃⌘R", "Ctrl+Return")] { s = s.replacingOccurrences(of: a, with: b) }
        for (a, b) in [("⌥⌘", "Ctrl+Alt+"), ("⌃⌘", "Ctrl+Alt+"), ("⇧⌘", "Alt+Shift+"), ("⌘", "Alt+"), ("⇧", "Shift+"), ("⌥", "Alt+"), ("⌃", "Ctrl+")] { s = s.replacingOccurrences(of: a, with: b) }
        let server = Files.executable.deletingLastPathComponent().appendingPathComponent(App.command + "-mcp").path
        for (a, b) in [("/Applications/MacSpectrum.app/Contents/MacOS/macspectrum-mcp", server), ("in the Finder", "in Files"), ("your Mac’s", "your computer’s"), ("On the Mac", "On the keyboard"), ("on this Mac", "on this computer"),
                       ("Control and Option", "Ctrl and Alt"), ("Control or Option", "Ctrl or AltGr"), ("| Return |", "| Enter |"), ("| Delete |", "| Backspace |"), ("your Mac", "your computer"), ("Settings", "Preferences")] { s = s.replacingOccurrences(of: a, with: b) }
        return s
    }
}
