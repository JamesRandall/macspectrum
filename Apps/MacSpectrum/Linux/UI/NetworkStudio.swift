import SinclairKit
import CGtk
import Foundation

/// Several machines on one wire, on a canvas, all of them running.
@MainActor
enum NetworkStudio {
    private static var session: NetworkSession { .shared }

    static func make() -> Window {
        let title = WindowTitle("Network Studio"), bar = HeaderBar(title: title)
        let w = toolWindow("Network Studio", 1180, 780, header: bar, body())
        w.minimumSize(width: 900, height: 560)

        let bulb = DrawingArea(width: 9, height: 9) { c, _, _ in
            if session.isBusy { c.paint(Paint(0.19, 0.82, 0.35)) } else { c.color(0.5, 0.5, 0.5, 0.4) }
            c.circle(4.5, 4.5, radius: 4.5); c.fill()
        }.align(vertical: GTK_ALIGN_CENTER)
        let wire = Box(.horizontal, spacing: 6) { bulb; Label("Wire", style: "caption") }.margin(horizontal: 6)
        let pause = Button(icon: "media-playback-pause-symbolic") { session.togglePause() }
        let machines = ["48k", "plus", "128k", "plus2", "ql"].compactMap(Model.named)
        for m in machines { w.action("add-" + m.id) { session.add(m.id) } }
        let add = MenuButton(icon: "list-add-symbolic", menu: Menu { for m in machines { MenuItem(m.name, "win.add-" + m.id) } }).tooltip("Put another machine on the wire").accessibleLabel("Add a Machine")
        let save = Button(icon: "document-save-symbolic") { session.save() }.tooltip("Save the network, with every machine as it is").accessibleLabel("Save")
        let shut = Button(icon: "system-shutdown-symbolic") { session.putAway() }.tooltip("Switch it all off. It’s kept, to carry on with").accessibleLabel("Close Network")
        bar.start(add).start(pause).start(wire).end(shut).end(save)
        w.track {
            title.subtitle = session.isOpen ? "\(session.name) · \(session.stations.count) machine\(session.stations.count == 1 ? "" : "s")" : ""
            for b in [wire, pause, save, shut] as [Widget] { b.isVisible = session.isOpen }
            pause.iconName = session.paused ? "media-playback-start-symbolic" : "media-playback-pause-symbolic"
            pause.tooltip(session.paused ? "Carry on" : "Pause every machine").accessibleLabel(session.paused ? "Resume" : "Pause")
            wire.accessibleLabel(session.isBusy ? "The wire’s busy" : "The wire’s quiet")
            bulb.queueDraw()
        }
        says(w, "Network Studio", { session.error }) { session.error = nil }
        w.onDestroy { if !AppSettings.isSelfTest { session.putAway() } }
        return w
    }

    private static func body() -> Widget {
        let bin = Bin().expand()
        var open: Bool?
        bin.track {
            let now = session.isOpen
            guard now != open else { return }
            open = now
            // (Not in here, where everything they looked at would be followed.)
            MainLoop.after(0) { bin.child = now ? studio() : start() }
        }
        return bin
    }

    // MARK: Before there's one

    private static func start() -> Widget {
        let icons = ["envelope": "mail-unread-symbolic", "graduationcap": "system-users-symbolic", "plus": "list-add-symbolic"]
        return ScrolledWindow(Box(.vertical, spacing: 26) {
            Box(.vertical, spacing: 8) {
                Label("Network Studio", style: "title-1").centred()
                Label("ZX Net joined up to 64 Spectrums with a cable through their Interface 1s. The QL has the same socket.", style: "dim-label").wrap().centred()
            }
            Box(.horizontal, spacing: 16) {
                for t in NetworkTemplate.all {
                    Button(child: Box(.vertical, spacing: 10) {
                        Icon(icons[t.symbol] ?? "network-wired-symbolic", size: 28).style("cyan").align(horizontal: GTK_ALIGN_START)
                        Label(t.name, style: "heading").xalign(0).wrap()
                        Label(t.about, style: "dim-label", "plain").xalign(0).wrap().maxWidthChars(26)
                    }.size(width: 220, height: 170)) { session.begin(t) }.style("flat", "plate").accessibleLabel(t.name)
                }
            }.homogeneous().align(horizontal: GTK_ALIGN_CENTER)
            Box(.horizontal, spacing: 10) {
                Button("Open a Network…") { session.openFile() }
                if FileManager.default.fileExists(atPath: NetworkSession.last.path) { Button("Carry On With the Last One") { session.open(NetworkSession.last) } }
            }.align(horizontal: GTK_ALIGN_CENTER)
        }.margin(30).align(vertical: GTK_ALIGN_CENTER), horizontal: GTK_POLICY_NEVER).expand()
    }

    // MARK: The studio

    private static func studio() -> Widget {
        let traffic = DrawingArea { _, _, _ in }
        traffic.setDraw { [unowned traffic] c, w, _ in strip(c, w, traffic) }
        traffic.accessibleLabel("Traffic on the wire over the last thirty seconds")
        traffic.track { _ = session.traffic; traffic.contentSize(height: Int32(24 + 12 * session.stations.count)); traffic.queueDraw() }
        let left = Box(.vertical) { Canvas().area; Separator(); traffic }.size(width: 460), panel = Bin().size(width: 380)
        var shown: UUID?
        panel.track {
            let id = session.station(session.selected)?.id
            panel.isVisible = id != nil
            guard id != shown else { return }
            shown = id
            MainLoop.after(0) { panel.child = session.station(id).map(station) }
        }
        return Paned(.horizontal, start: left, end: panel, position: 770).resizes(start: true, end: false).expand()
    }

    /// Who's been on the wire, for the last half a minute.
    private static func strip(_ c: Cairo, _ width: Double, _ on: Widget) {
        let left = 110.0, w = (width - left - 12) / 300, traffic = session.traffic
        for (i, m) in session.stations.enumerated() {
            let y = 12 + Double(i) * 12
            c.foreground(of: on, alpha: 0.6); c.text(m.station ?? "", x: 10, y: y - 2, font: "Sans 9px", width: left - 14)
            c.foreground(of: on, alpha: 0.05); c.rectangle(left, y, 300 * w, 8); c.fill()
            c.paint(Look.cyan)
            for (n, bits) in traffic.enumerated() where bits >> i & 1 != 0 { c.rectangle(left + Double(300 - traffic.count + n) * w, y, w + 0.4, 8) }
            c.fill()
        }
    }

    /// The machine that's chosen, to use.
    private static func station(_ m: Machine) -> Widget {
        let screen = Badges.over(Television(m).area, m)
        gtk_widget_set_overflow(screen.widget, GTK_OVERFLOW_HIDDEN)
        let name = Entry(text: m.station ?? "", placeholder: "Name").expand(horizontal: true)
        name.onActivate { session.rename(m, name.text) }
        let more = Button("More")
        more.onClicked { contextMenu(more, Double(more.width) / 2, Double(more.height), items(m)) }
        let box = Box(.vertical, spacing: 12) {
            AspectFrame(screen, 4 / 3)
            Label("Click the screen, and type. You hear this one.", style: "caption", "dim-label").xalign(0)
            Box(.horizontal, spacing: 8) { name; Label(m.model.name, style: "dim-label") }
            Box(.horizontal, spacing: 8) { Button("Open in a Window") { Windows.openMachine(m) }; Button("Debugger") { Windows.open(.debugger) }; more }
            Separator()
            Label(m.model.family == .ql ? "NET 1 makes this station 1. LBYTES neti_2,address reads from station 2, and OPEN #4,neto_2 writes to it."
                : "FORMAT \"n\";1 makes this station 1. OPEN #4;\"n\";2 is a channel to station 2: PRINT #4 sends, once it’s closed or its buffer’s full, and INPUT #4 waits to hear.", style: "dim-label").xalign(0).wrap().selectable().focusable(false)
        }.margin(14)
        // (A machine with a window of its own says it there.)
        says(box, App.name, { Windows.existing(m) == nil ? m.error : nil }) { m.error = nil }
        return ScrolledWindow(box, horizontal: GTK_POLICY_NEVER)
    }

    fileprivate static func items(_ m: Machine) -> [(String, (@MainActor () -> Void)?)] {
        [("Open in a Window", { Windows.openMachine(m) }), ("Debugger", { session.selected = m.id; Windows.open(.debugger) }), ("Hardware…", { session.selected = m.id; Windows.open(.hardware) }), ("", nil),
         ("Reset", { m.reset() }), ("Take Off the Network", { session.remove(m) })]
    }
}

/// Keeps to a shape.
@MainActor
final class AspectFrame: Widget {
    init(_ child: Widget, _ ratio: Float) {
        super.init(gtk_aspect_frame_new(0.5, 0, ratio, 0))
        gtk_aspect_frame_set_child(cast(widget), child.widget)
        // (It only asks for what its child has to have.)
        child.size(width: 280, height: Int32(280 / ratio))
        expand(horizontal: true)
    }
}

/// The machines where they've been put, and the wire between them.
@MainActor
private final class Canvas {
    let area = DrawingArea { _, _, _ in }
    private var session: NetworkSession { .shared }
    private let size = (width: 212.0, height: 190.0)
    private var dragging: (machine: Machine, x: Double, y: Double)?

    init() {
        area.setDraw { [unowned self] c, w, h in draw(c, w, h) }
        area.focusable(true).expand().keep(self)
        var last = 0.0
        area.onTick { [weak area] _ in
            let t = CACurrentMediaTime()
            if t - last > 1.0 / 25 - 0.004 { last = t; area?.queueDraw() }
            return true
        }
        area.onClick { [unowned self] n, x, y in
            area.grabFocus()
            guard let m = machine(x, y) else { return }
            session.selected = m.id
            if n == 2 { Windows.openMachine(m) }
        }
        area.onContextClick { [unowned self] x, y in if let m = machine(x, y) { contextMenu(area, x, y, NetworkStudio.items(m)) } }
        let drag = DragGesture()
        drag.onBegin { [unowned self] x, y in dragging = machine(x, y).map { let p = place($0); return ($0, p.x, p.y) } }
        drag.onUpdate { [unowned self] dx, dy in
            guard let d = dragging, abs(dx) + abs(dy) > 4 else { return }
            session.selected = d.machine.id
            session.places[d.machine.id] = CGPoint(x: min(0.98, max(0.02, (d.x + dx) / Double(area.width))), y: min(0.85, max(0.05, (d.y + dy) / Double(area.height))))
        }
        area.add(drag)
        // By the keyboard: the arrows go from one to another, and Return opens it.
        let keys = KeyController()
        keys.onPressed { [unowned self] v, _, s in
            guard s.rawValue & (GDK_CONTROL_MASK.rawValue | GDK_ALT_MASK.rawValue) == 0, let i = session.stations.firstIndex(where: { $0.id == session.selected }) else { return false }
            switch Int32(v) {
            case GDK_KEY_Left, GDK_KEY_Up: session.selected = session.stations[max(0, i - 1)].id
            case GDK_KEY_Right, GDK_KEY_Down: session.selected = session.stations[min(session.stations.count - 1, i + 1)].id
            case GDK_KEY_Return: Windows.openMachine(session.stations[i])
            default: return false
            }
            return true
        }
        area.add(keys)
        area.track { [unowned self] in
            area.accessibleLabel("On the wire: " + session.stations.map { "\($0.station ?? ""), a \($0.model.name)\($0.id == session.selected ? ", chosen" : "")" }.joined(separator: "; "))
        }
    }

    private func place(_ m: Machine) -> (x: Double, y: Double) {
        let p = session.places[m.id] ?? .zero, w = Double(area.width), h = Double(area.height)
        return (min(w - size.width / 2 - 8, max(size.width / 2 + 8, p.x * w)), min(h * 0.94 - size.height / 2 - 14, max(size.height / 2 + 8, p.y * h)))
    }
    private func machine(_ x: Double, _ y: Double) -> Machine? {
        session.stations.last { let p = place($0); return abs(x - p.x) <= size.width / 2 && abs(y - p.y) <= size.height / 2 }
    }

    private func draw(_ c: Cairo, _ w: Double, _ h: Double) {
        let bus = h * 0.94, bits = session.traffic.last ?? 0, stations = session.stations
        c.foreground(of: area, alpha: 0.04); c.rectangle(0, 0, w, h); c.fill()
        c.foreground(of: area, alpha: 0.14)
        for x in stride(from: 12.0, to: w, by: 24) { for y in stride(from: 12.0, to: h, by: 24) { c.rectangle(x, y, 1.5, 1.5) } }
        c.fill()
        // The wire, and a lead from it to each. (Lit, when it's in use.)
        let lit = { (on: Bool) in if on { c.paint(Look.cyan) } else { c.color(0.55, 0.55, 0.55, 0.8) } }
        let xs = stations.map { place($0).x }
        if let a = xs.min(), let b = xs.max() { lit(bits != 0); c.move(a, bus); c.line(b, bus); c.stroke(width: 4) }
        for (i, m) in stations.enumerated() {
            let p = place(m)
            lit(bits >> i & 1 != 0)
            c.move(p.x, p.y + size.height / 2); c.line(p.x, bus); c.stroke(width: 2.5)
            c.circle(p.x, bus, radius: 5); c.fill()
        }
        for m in stations { card(c, m) }
    }

    private func card(_ c: Cairo, _ m: Machine) {
        let p = place(m), x = p.x - size.width / 2, y = p.y - size.height / 2, chosen = session.selected == m.id, dark = adw_style_manager_get_dark(adw_style_manager_get_default()) != 0
        for i in 1...4 { c.color(0, 0, 0, 0.05); c.roundedRectangle(x - Double(i), y + 2 - Double(i), size.width + 2 * Double(i), size.height + 2 * Double(i), radius: 10 + Double(i)); c.fill() }
        c.roundedRectangle(x, y, size.width, size.height, radius: 10)
        c.color(dark ? 0.2 : 0.98, dark ? 0.2 : 0.98, dark ? 0.21 : 0.98)
        c.fill()
        // Its screen, as big as leaves room for its name.
        let (w, h) = (size.width - 16, size.height - 40)
        c.save()
        c.roundedRectangle(x + 8, y + 8, w, h, radius: 5)
        c.clip()
        c.color(0, 0, 0); c.rectangle(x + 8, y + 8, w, h); c.fill()
        if let i = m.host?.published.picture.image { c.image(PlatformImage(i), x: x + 8, y: y + 8, width: w, height: h) }
        c.restore()
        let line = y + size.height - 26
        if m.lights.contains(.network) { c.paint(Look.cyan) } else { c.color(0.5, 0.5, 0.5, 0.4) }
        c.circle(x + 13, line + 9, radius: 3.5); c.fill()
        let kind = c.measure(m.model.short, font: "Sans 11px")
        c.foreground(of: area, alpha: 0.6); c.text(m.model.short, x: x + size.width - 9 - kind.width, y: line + 1, font: "Sans 11px")
        // (It's stopped at a breakpoint.)
        let stopped = m.stopReason != nil
        if stopped { c.paint(Ink.red); c.circle(x + size.width - 18 - kind.width, line + 9, radius: 4); c.fill() }
        c.foreground(of: area); c.text(m.station ?? "", x: x + 22, y: line, font: "Sans Bold 12px", width: size.width - 36 - kind.width - (stopped ? 12 : 0))
        c.roundedRectangle(x, y, size.width, size.height, radius: 10)
        if chosen { c.accent(); c.stroke(width: 2.5) } else { c.color(0.5, 0.5, 0.5, 0.35); c.stroke(width: 1) }
    }
}
