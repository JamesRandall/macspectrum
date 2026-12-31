import SinclairKit
import CGtk
import Foundation

/// The BASIC program: to watch as it runs, with breakpoints on its lines, or
/// to change in a proper editor.
@MainActor
final class BasicProgram {
    private(set) static weak var shown: BasicProgram?
    let box = Box(.vertical).style("view")
    private let m: Machine, area = DrawingArea { _, _, _ in }, scroller: ScrolledWindow, editor = TextView(editable: true, monospace: true).margins(10), pages = Stack()
    private var d: DebuggerModel { m.debugger }
    private var editing = false { didSet { show() } }
    private var showing = 0
    private let status = Label("", style: "dim-label").xalign(0).expand(horizontal: true)
    private let edit = Button("Edit").tooltip("Change the program here"), cancel = Button("Cancel"), put = Button("Put It In").tooltip("Make this the computer’s program"),
                go = Button("Run").style("suggested-action").tooltip("Put it in and run it (Ctrl+Return)")
    private static let font = "Monospace 9.5", row = 20.0

    init(_ m: Machine) {
        self.m = m
        scroller = ScrolledWindow(area.expand()).expand()
        let none = StatusPage(icon: "accessories-text-editor-symbolic", title: "No program", description: "Type one on the computer, load one, or write one here with Edit.").compact().canTarget(false)
        pages.add(Overlay(scroller) { none }, name: "watch").add(ScrolledWindow(editor).expand(), name: "edit").expand()
        box.append(Box(.horizontal, spacing: 8) { status; edit; cancel; put; go }.margin(8))
        box.append(Separator())
        box.append(pages)
        box.keep(self)
        edit.onClicked { [unowned self] in editor.text = d.basic.map { "\($0.number) \($0.text)" }.joined(separator: "\n"); editing = true; editor.grabFocus() }
        cancel.onClicked { [unowned self] in editing = false }
        put.onClicked { [unowned self] in send(run: false) }
        go.onClicked { [unowned self] in run() }
        area.setDraw { [unowned self] c, w, _ in draw(c, w) }
        area.onClick { [unowned self] _, x, y in if x < 26, let l = line(y) { d.toggle(line: l.number) } }
        area.onContextClick { [unowned self] x, y in
            guard let l = line(y) else { return }
            let d = d
            contextMenu(area, x, y, [(stops.contains(l.number) ? "Don’t Stop Here" : "Stop Here", { d.toggle(line: l.number) }),
                                     ("Stop Here Only If…", { Ask.words("Stop at line \(l.number) only if", "An expression of registers, symbols and memory, such as [$5C78] > 100.", "", "_Set") { d.run("add_breakpoint", ["kind": "basic", "line": l.number, "condition": $0]) } }),
                                     ("Log Instead of Stopping", { d.run("add_breakpoint", ["kind": "basic", "line": l.number, "log": "line \(l.number)"]) }), ("", nil), ("Copy", { Clipboard.setText("\(l.number) \(l.text)") })])
        }
        box.track { [unowned self] in
            none.isVisible = d.basic.isEmpty
            status.text = d.basicLine > 0 ? "Running line \(d.basicLine)\(d.statement.map { $0 > 1 ? ", statement \($0)" : "" } ?? "")" : d.basic.isEmpty ? "No program" : "\(d.basic.count) line\(d.basic.count == 1 ? "" : "s")"
            _ = d.breakpoints
            area.contentSize(width: Int32(90 + 8 * (d.basic.map(\.text.count).max() ?? 0)), height: Int32(12 + Self.row * Double(d.basic.count)))
            area.accessibleLabel("The program: " + d.basic.map { "\($0.number) \($0.text)" }.joined(separator: "\n"))
            area.queueDraw()
            if d.basicLine != showing { showing = d.basicLine; if m.paused, showing > 0 { MainLoop.after(0.05) { [weak self] in self?.follow() } } }
        }
        show()
        Self.shown = self
    }
    private var stops: Set<Int> { Set(d.breakpoints.filter { $0.kind == "basic" && $0.enabled }.map { Int($0.address) }) }
    private func line(_ y: Double) -> DebuggerModel.BasicLine? { let i = Int((y - 6) / Self.row); return y >= 6 && d.basic.indices.contains(i) ? d.basic[i] : nil }
    private func show() {
        pages.visible = editing ? "edit" : "watch"
        edit.isVisible = !editing
        for b in [cancel, put, go] { b.isVisible = editing }
    }
    private func follow() {
        guard let i = d.basic.firstIndex(where: { $0.number == d.basicLine }) else { return }
        let a = gtk_scrolled_window_get_vadjustment(cast(scroller.widget)), page = gtk_adjustment_get_page_size(a)
        gtk_adjustment_set_value(a, max(0, 6 + Double(i) * Self.row - page / 2))
    }

    private func draw(_ c: Cairo, _ w: Double) {
        let stops = stops
        for (i, l) in d.basic.enumerated() {
            let y = 6 + Double(i) * Self.row, mid = y + Self.row / 2, stop = stops.contains(l.number)
            if l.number == d.basicLine { c.accent(alpha: 0.18); c.rectangle(0, y, w, Self.row); c.fill() }
            c.foreground(of: area, alpha: 0.04); c.rectangle(0, y, 26, Self.row); c.fill()
            if stop { c.paint(Ink.red); c.circle(14, mid, radius: 6.5); c.fill() }
            if l.number == d.basicLine {
                if stop { c.color(1, 1, 1) } else { c.accent() }
                c.move(11, mid - 4); c.line(18, mid); c.line(11, mid + 4); c.fill()
            }
            let n = "\(l.number)"
            c.foreground(of: area, alpha: 0.6)
            c.text(n, x: 72 - c.measure(n, font: Self.font).width, y: y + 2, font: Self.font)
            c.foreground(of: area)
            c.text(l.text, x: 82, y: y + 2, font: Self.font)
        }
    }

    func run() { if editing { send(run: true) } }
    private func send(run: Bool) {
        guard let h = m.host else { return }
        let t = editor.text
        do {
            _ = try h.ask { try $0.command("set_listing", ["text": t, "run": run, "restart": true]) }
            editing = false
            m.resume()
            if run { Windows.openMachine(m) }
        } catch { d.error = error.localizedDescription }
    }
}

/// Beside it: its variables, what's being watched, and stopping on errors.
@MainActor
enum BasicSide {
    static func make(_ d: DebuggerModel) -> Widget {
        let names = Table(), none = StatusPage(title: "No variables", description: "They appear as the program makes them.").compact().canTarget(false)
        var all: [DebuggerModel.Variable] = []
        names.column("Variable", width: 100, monospace: true) { all[$0].name }
        names.column("Value", expand: true, monospace: true) { all[$0].value }
        names.track { none.isVisible = d.variables.isEmpty; if d.variables != all { all = d.variables; names.reload(count: all.count) } }
        names.onContextClick { x, y in
            guard let i = names.selectedRows.first, all.indices.contains(i) else { return }
            let v = all[i]
            contextMenu(names, x, y, [("Watch", { d.watches.append(.init(text: v.name)); d.refresh() }), ("Show in Memory", { d.memoryTop = v.address & ~15 })])
        }
        let errors = CheckButton("Stop when there’s an error") { if $0 != d.stopsOnErrors { d.stopsOnErrors = $0 } }
        errors.track { errors.isOn = d.stopsOnErrors }
        let list = Box(.vertical, spacing: 4)
        list.track {
            list.set {
                for w in d.watches {
                    Box(.horizontal, spacing: 8) {
                        Label(w.text, style: "mono").xalign(0).ellipsize().expand(horizontal: true)
                        Label(w.value, style: "mono").ellipsize()
                        Button(icon: "list-remove-symbolic") { d.watches.removeAll { $0.id == w.id } }.style("flat", "circular").accessibleLabel("Stop watching \(w.text)")
                    }
                }
            }
        }
        let new = Entry(placeholder: "A variable, or an expression such as w[$5C53]").monospace()
        new.onActivate { if !new.text.isEmpty { d.watches.append(.init(text: new.text)); new.text = ""; d.refresh() } }
        let below = Box(.vertical, spacing: 8) { errors; Label("Watches", style: "heading").xalign(0); list; new }.margin(12)
        return Paned(.vertical, start: Overlay(ScrolledWindow(names).expand()) { none }, end: ScrolledWindow(below, horizontal: GTK_POLICY_NEVER), position: 480).resizes(start: true, end: false).expand()
    }
}
