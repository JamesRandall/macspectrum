import SinclairKit
import CGtk
import Foundation

/// Everything that's been printed, on paper or on the ZX Printer's roll.
@MainActor
enum PrintCentreWindow {
    static func make() -> Window {
        let centre = PrintCentre.shared, title = WindowTitle("Print Centre"), w = Window(title: "Print Centre", width: 780, height: 720)
        w.minimumSize(width: 660, height: 480)
        var zoom = 1.0
        let sheets = Box(.vertical, spacing: 18).margin(24).align(horizontal: GTK_ALIGN_CENTER), pages = ScrolledWindow(sheets).expand().style("paper-back")
        let paper = DrawingArea { c, w, h in if let i = Self.roll { c.image(i, x: 0, y: 0, width: w, height: h) } }.margin(24).align(horizontal: GTK_ALIGN_CENTER, vertical: GTK_ALIGN_START)
        let strip = ScrolledWindow(paper).expand().style("paper-back")
        let empty = StatusPage(icon: "printer-symbolic", title: "Nothing Printed", description: "In BASIC, LPRINT prints a line, LLIST the program and COPY the screen, if there’s a printer: see Machine ▸ Hardware. On a QL, it’s OPEN #5,SER1.")
        let stack = Stack().add(empty, name: "empty").add(pages, name: "pages").add(strip, name: "roll").expand()

        var areas: [DrawingArea] = []
        func resize() {
            let size = centre.settings.paper.size
            for a in areas { a.contentSize(width: Int32(size.width * zoom), height: Int32(size.height * zoom)) }
            if let r = centre.roll { paper.contentSize(width: Int32(420 * zoom), height: Int32(420 * zoom * Double(r.height) / Double(r.width))) }
        }
        func fill() {
            let p = centre.pages, font = centre.font
            // (Only those there weren't.)
            while areas.count > p.pageCount { sheets.remove(areas.removeLast()) }
            while areas.count < p.pageCount {
                let i = areas.count
                let a = DrawingArea { c, w, h in
                    let p = centre.pages, size = p.settings.paper.size
                    guard i < p.pageCount else { return }
                    c.scale(w / size.width, h / size.height)
                    p.draw(page: i, in: c.context, font: font)
                }
                areas.append(a)
                sheets.append(a)
            }
            for (i, a) in areas.enumerated() { a.accessibleLabel("Page \(i + 1): \(p.text(page: i))"); a.queueDraw() }
            Self.roll = centre.roll.map { PlatformImage($0) }
            paper.accessibleLabel("The ZX Printer’s paper, \(centre.dots.count / 32) rows of dots")
            paper.queueDraw()
            resize()
            if centre.showsRoll { MainLoop.after(0.1) { strip.scrollToEnd() } }
        }

        let which = ToggleGroup(["Paper", "ZX Printer"], selected: centre.showsRoll ? 1 : 0) { centre.showsRoll = $0 == 1 }.accessibleLabel("Show")
        let middle = Box(.vertical, spacing: 2) { title; which }
        let styles = PrintSettings.Style.allCases, papers = PrintSettings.Paper.allCases
        let style = DropDown(styles.map(\.displayName), selected: styles.firstIndex(of: centre.settings.style) ?? 0) { if centre.settings.style != styles[$0] { centre.settings.style = styles[$0] } }.tooltip("Clean type, or dots as a dot-matrix printer makes them")
        let size = DropDown(papers.map(\.displayName), selected: papers.firstIndex(of: centre.settings.paper) ?? 0) { if centre.settings.paper != papers[$0] { centre.settings.paper = papers[$0] } }.tooltip("The paper it’s printed on")
        let scale = Scale(value: 1, range: 0.5...2, step: 0.05) { zoom = $0; resize() }.drawValue(false).size(width: 110).tooltip("Zoom").accessibleLabel("Zoom")
        let save = Button(icon: "document-save-as-symbolic") { centre.exportPDF() }.tooltip("Save it as a PDF").accessibleLabel("Export PDF")
        let print = Button(icon: "printer-symbolic") { centre.printOnPaper(over: w) }.tooltip("Print it on the computer’s printer").accessibleLabel("Print")
        let clear = Button(icon: "user-trash-symbolic") { centre.clear() }.tooltip("Throw the paper away").accessibleLabel("Clear")
        let bar = HeaderBar(title: middle).start(style).start(size).end(clear).end(print).end(save).end(scale)
        w.content = ToolbarView(content: stack).top(bar)

        w.track {
            stack.visible = centre.isEmpty ? "empty" : centre.showsRoll ? "roll" : "pages"
            let n = centre.pages.pageCount
            title.subtitle = centre.isEmpty ? "" : centre.showsRoll ? "ZX Printer" : "\(n) page\(n == 1 ? "" : "s")"
            which.isVisible = !centre.bytes.isEmpty && !centre.dots.isEmpty
            title.isVisible = !which.isVisible
            which.selected = centre.showsRoll ? 1 : 0
            style.isEnabled = !centre.showsRoll; size.isEnabled = !centre.showsRoll
            for b in [save, print, clear] { b.isEnabled = !centre.isEmpty }
            _ = (centre.roll, centre.settings)
            MainLoop.after(0) { fill() }
        }
        w.onDestroy { Self.roll = nil }
        return w
    }
    private static var roll: PlatformImage?
}
