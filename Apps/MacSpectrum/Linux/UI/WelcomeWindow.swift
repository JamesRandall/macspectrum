import SinclairKit
import CGtk
import Foundation
import Observation

/// The first thing MacSpectrum shows (unless Preferences says otherwise): the
/// machines along a rail by year, its four parts, and things worth trying.
@MainActor
enum WelcomeWindow {
    private static func go(_ run: () -> Void) { run(); Windows.close(.welcome) }

    @MainActor @Observable final class Choice { var model = Model.named(AppSettings.shared.model) ?? .standard }

    static func make() -> Window {
        let choice = Choice()
        let body = Box(.vertical, spacing: 18) {
            hero(choice)
            rail(choice)
            Box(.horizontal, spacing: 16) {
                card("yellow", "in-yellow", "view-grid-symbolic", "Game Library", "Drag in your tapes, discs and snapshots, or a whole folder of them. They’re named, sorted and ready, on the right machine, with your last five saves of each.", Art.covers(), "Browse Games") { Windows.open(.library) }
                card("green", "in-green", "edit-find-symbolic", "The Debugger", "Step forwards, or backwards, through machine code or BASIC. Watch memory, find the sprites in it, and see what’s eating the frame.", Art.code(), "Open the Debugger") { _ = Fleet.shared.current; Windows.open(.debugger) }
                card("cyan-edge", "in-cyan", "network-wired-symbolic", "Network Studio", "Spectrums with Interface 1s on one wire, each running for real: pass a message, or send a class its lesson.", Art.wire(), "Open the Studio") { Windows.open(.network) }
            }.homogeneous()
            explore()
            footer()
        }.margin(top: 0, bottom: 16, start: 40, end: 40)
        let scroller = ScrolledWindow(body, horizontal: GTK_POLICY_NEVER).expand()
        let stripes = DrawingArea(width: 250, height: 250) { c, w, _ in Rainbow.draw(c, 0, 0, w, 34) }.align(horizontal: GTK_ALIGN_END, vertical: GTK_ALIGN_START).canTarget(false)
        let title = "Welcome to \(App.name)", w = Window(title: title, width: 1080, height: 900)
        // (The stripes go right into the corner, under the header bar and over what's behind it all.)
        let front = ToolbarView(content: scroller).top(HeaderBar(title: Label("")))
        w.content = Overlay(Box(.vertical).expand()) { stripes; front }
        w.style("home")
        w.minimumSize(width: 900, height: 480)
        body.onDropFiles { urls, _, _ in
            guard let u = urls.first(where: Machine.canOpen) else { return false }
            go { Fleet.shared.current.open(u) }
            return true
        }
        return w
    }

    // MARK: Hero

    private static func hero(_ choice: Choice) -> Widget {
        let power = Label("", style: "heading"), on = Button(child: Box(.horizontal, spacing: 8) { Icon("system-shutdown-symbolic"); power }.align(horizontal: GTK_ALIGN_CENTER)) { go { Fleet.shared.new(model: choice.model.id) } }.style("switch-on").tooltip("Open one in a window").size(width: 210, height: 40)
        let live = Bin()
        live.track { let m = choice.model; power.text = "Switch On the \(m.short)"; MainLoop.after(0) { live.child = LiveScreen.make(m.id) } }
        return Box(.horizontal, spacing: 36) {
            Box(.vertical, spacing: 12) {
                Label(App.name, style: "hero").xalign(0)
                Label("Every computer Sinclair made, from the ZX80 to the QL, on your computer. Switch one on and type, load a tape, or take the whole thing apart while it runs.", style: "title-4", "dim-label").xalign(0).wrap().maxWidthChars(50)
                Box(.horizontal, spacing: 10) {
                    on
                    // (This goes once there's something in a machine.)
                    Button("Open a File…") { Machine.openFile { go {} } }.tooltip("A tape, disc, cartridge, snapshot or program")
                    if let g = GameLibrary.shared.recent.first {
                        Button(child: Label("Continue \(g.title)").ellipsize()) { go { Fleet.shared.current.play(g, resume: true) } }.tooltip("Pick up where you left off")
                    }
                }.margin(top: 6)
            }.expand(horizontal: true).align(vertical: GTK_ALIGN_CENTER)
            live.align(vertical: GTK_ALIGN_CENTER).margin(end: 70)
        }
    }

    // MARK: The machines

    /// The Sinclair machines in the order they came. Each is drawn in code.
    private static func rail(_ choice: Choice) -> Widget {
        let models = Model.all.sorted { ($0.year, $0.id == "ts1000" ? 1 : 0) < ($1.year, $1.id == "ts1000" ? 1 : 0) }
        let about = Label("", style: "dim-label").wrap().centred()
        about.track { about.text = choice.model.about }
        let start = { (m: Model) in go { Fleet.shared.new(model: m.id) } }
        let row = Box(.horizontal) {
            for (i, m) in models.enumerated() {
                let name = Label(m.short, style: "caption").ellipsize().xalign(0.5)
                let art = DrawingArea(width: 84, height: 48) { c, w, h in
                    let on = choice.model == m, by = on ? 1.0 : 0.92
                    c.translate(w * (1 - by) / 2, h * (1 - by) / 2)
                    c.scale(by, by)
                    MachineArt.draw(c, m.id, 0, 0, w, h, on ? 1 : 0.62)
                }.align(horizontal: GTK_ALIGN_CENTER)
                // The rail itself, with a year where it changes.
                let line = DrawingArea(height: 12) { c, w, h in
                    c.color(1, 1, 1, 0.22); c.rectangle(0, h / 2 - 0.75, w, 1.5); c.fill()
                    let on = choice.model == m
                    if on { c.paint(Paint(1, 0.27, 0.23)) } else { c.color(0.55, 0.55, 0.55) }
                    c.circle(w / 2, h / 2, radius: on ? 5.5 : 3.5); c.fill()
                }
                let b = Button(child: Box(.vertical, spacing: 7) { art; line; Label(i == 0 || models[i - 1].year != m.year ? "\(m.year)" : " ", style: "caption", "dim-label", "numeric").xalign(0.5); name }) { if choice.model == m { start(m) } else { choice.model = m } }.style("flat", "rail").expand(horizontal: true)
                b.track {
                    let on = choice.model == m
                    b.tooltip(on ? "Click again to switch it on" : m.about).accessibleLabel("\(m.name), \(m.year)\(on ? ", chosen" : "")")
                    name.setStyle("caption-heading", on)
                    name.setStyle("dim-label", !on)
                    art.queueDraw(); line.queueDraw()
                }
            }
        }.homogeneous()
        return Box(.vertical, spacing: 8) { row; about }
    }

    // MARK: The parts

    private static func card(_ edge: String, _ ink: String, _ icon: String, _ title: String, _ blurb: String, _ art: Widget, _ action: String, _ run: @escaping () -> Void) -> Widget {
        Box(.vertical, spacing: 12) {
            art.size(height: 84)
            Box(.horizontal, spacing: 8) { Icon(icon).style(ink); Label(title, style: "title-4").xalign(0) }
            Label(blurb, style: "dim-label").xalign(0).wrap().align(vertical: GTK_ALIGN_START).expand(vertical: true)
            Button(action) { go(run) }.size(height: 38)
        }.style("home-card", edge)
    }

    private static func explore() -> Widget {
        Box(.horizontal, spacing: 12) {
            tile("network-server-symbolic", "in-purple", "Let an AI drive", "Connect an agent with MCP") { Windows.open(.agentSetup) }
            tile("application-x-firmware-symbolic", "in-red", "Plug things in", "Interfaces, printers, joysticks") { Windows.open(.hardware) }
            tile("help-browser-symbolic", "in-green", "Getting started", "The guides") { Windows.guide() }
            tile("starred-symbolic", "in-blue", "What’s new in \(WhatsNew.version)", "Everything in this version", new: WhatsNew.unseen) { Windows.open(.whatsNew) }
        }.homogeneous()
    }
    private static func tile(_ icon: String, _ ink: String, _ title: String, _ detail: String, new: Bool = false, _ run: @escaping () -> Void) -> Widget {
        let badge = Label("New", style: "new").align(vertical: GTK_ALIGN_CENTER)
        badge.isVisible = new
        return Button(child: Box(.horizontal, spacing: 10) {
            Icon(icon, size: 20).style(ink)
            Box(.vertical, spacing: 2) { Label(title, style: "heading").xalign(0).ellipsize(); Label(detail, style: "caption", "dim-label").xalign(0).ellipsize() }.expand(horizontal: true)
            badge
        }) { badge.isVisible = false; run() }.style("explore")
    }

    private static func footer() -> Widget {
        let all = LaunchScreen.allCases
        return Box(.horizontal, spacing: 10) {
            Label("When \(App.name) opens, show", style: "dim-label")
            DropDown(all.map(\.title), selected: all.firstIndex(of: LaunchScreen.preference) ?? 0) { AppSettings.store.set(all[$0].rawValue, forKey: LaunchScreen.key) }
            Spacer()
            Label("Menu ▸ Welcome to \(App.name) brings this back.", style: "dim-label")
        }
    }
}

/// A machine from the front, near enough: its case, and its keys.
@MainActor
enum MachineArt {
    static func draw(_ c: Cairo, _ id: String, _ x0: Double, _ y0: Double, _ w: Double, _ h: Double, _ alpha: Double = 1) {
        func box(_ x: Double, _ y: Double, _ bw: Double, _ bh: Double, _ r: Double, _ p: Paint, _ a: Double = 1) {
            c.paint(p, a * alpha)
            c.roundedRectangle(x0 + x * w, y0 + y * h, bw * w, bh * h, radius: min(r, bw * w / 2, bh * h / 2))
            c.fill()
        }
        func keys(_ x: Double, _ y: Double, _ kw: Double, _ kh: Double, _ across: Int, _ down: Int, _ p: Paint, _ a: Double = 1) {
            let dx = kw / Double(across), dy = kh / Double(down), gap = 0.3
            for j in 0..<down { for i in 0..<across { box(x + Double(i) * dx, y + Double(j) * dy, dx * (1 - gap), dy * (1 - gap), 1, p, a) } }
        }
        func stripe(_ x: Double, _ y: Double, _ s: Double) {
            for (i, p) in Look.stripes.enumerated() {
                let a = x0 + (x + Double(i) * s) * w
                c.move(a + 0.09 * w, y0 + y * h); c.line(a + 0.09 * w + s * w, y0 + y * h)
                c.line(a + s * w, y0 + h * 0.98); c.line(a, y0 + h * 0.98)
                c.paint(p, alpha)
                c.fill()
            }
        }
        let grey = { (v: Double) in Paint(v, v, v) }, black = grey(0.13), dark = grey(0.2), key = grey(0.34), red = Paint(1, 0.27, 0.23)
        switch id {
        case "zx80":
            box(0.18, 0, 0.64, 1, 4, grey(0.92)); box(0.24, 0.1, 0.52, 0.22, 2, grey(0.8)); box(0.22, 0.5, 0.56, 0.42, 2, Paint(0.15, 0.35, 0.62))
            keys(0.24, 0.55, 0.52, 0.36, 10, 4, grey(1), 0.85)
        case "zx81", "ts1000":
            box(0.18, 0, 0.64, 1, 4, dark); box(0.22, 0.48, 0.56, 0.44, 2, black); keys(0.24, 0.53, 0.52, 0.36, 10, 4, grey(0.72)); box(0.6, 0.2, 0.18, 0.08, 1, red, id == "zx81" ? 0.8 : 0.4)
        case "16k", "48k":
            box(0.08, 0.05, 0.84, 0.92, 5, black); keys(0.14, 0.32, 0.72, 0.56, 10, 4, Paint(0.55, 0.6, 0.65)); stripe(0.76, 0.62, 0.035)
        case "ql":
            box(0, 0.12, 1, 0.8, 3, black); keys(0.04, 0.36, 0.62, 0.48, 14, 5, key); box(0.7, 0.36, 0.13, 0.3, 1, grey(0.05)); box(0.85, 0.36, 0.13, 0.3, 1, grey(0.05)); box(0.71, 0.58, 0.11, 0.04, 0, red)
        case "plus2":
            box(0, 0.12, 1, 0.8, 3, grey(0.55)); keys(0.04, 0.38, 0.6, 0.46, 13, 5, grey(0.22)); box(0.7, 0.36, 0.26, 0.42, 2, grey(0.35)); box(0.73, 0.42, 0.2, 0.16, 1, grey(0.12))
        case "plus2a", "plus3":
            box(0, 0.12, 1, 0.8, 3, black); keys(0.04, 0.38, 0.6, 0.46, 13, 5, key); box(0.7, 0.36, 0.26, 0.42, 2, dark)
            if id == "plus3" { box(0.73, 0.54, 0.2, 0.05, 0, grey(0)); box(0.74, 0.66, 0.04, 0.05, 0, red) } else { box(0.73, 0.42, 0.2, 0.16, 1, grey(0)) }
        default:
            // The Spectrum+ and the 128, with its heatsink down the side.
            box(0, 0.1, id == "128k" ? 0.94 : 1, 0.84, 3, black); keys(0.06, 0.34, 0.84, 0.5, 13, 5, key); stripe(0.8, 0.12, 0.028)
            if id == "128k" { for i in 0..<7 { box(0.95, 0.12 + Double(i) * 0.115, 0.05, 0.07, 1, grey(0.3)) } }
        }
    }
}

@MainActor
private enum Art {
    private static func back(_ c: Cairo, _ w: Double, _ h: Double) {
        c.roundedRectangle(0, 0, w, h, radius: 6)
        c.clip()
        c.color(0.06, 0.06, 0.06); c.rectangle(0, 0, w, h); c.fill()
    }
    /// Some covers, fanned out: the user's own, or the Classics'.
    static func covers() -> Widget {
        let l = GameLibrary.shared, mine = l.games.filter { l.cover($0) != nil }.prefix(5)
        let all: [Cover.What] = mine.count >= 5 ? mine.map { .of($0) } : [20, 6, 0, 2, 9].map { .of(Classic.all[$0]) }
        return DrawingArea(width: 200, height: 84) { c, w, h in
            back(c, w, h)
            for i in [0, 4, 1, 3, 2] {
                let place = Double(i) - 2
                c.save()
                // (Turned about the middle of its bottom edge.)
                c.translate(w / 2 + place * 40, h / 2 + 37.5 + abs(place) * 6 + 8)
                cairo_rotate(c.context, place * 9 * .pi / 180)
                c.translate(-30, -75)
                c.color(0, 0, 0, 0.35); c.roundedRectangle(-2, 0, 64, 79, radius: 6); c.fill()
                c.roundedRectangle(0, 0, 60, 75, radius: 4)
                c.clip()
                Cover.draw(c, all[i], 60, 75)
                c.restore()
            }
        }.canTarget(false)
    }
    /// Code scrolling past a breakpoint.
    private static let lines = ["ld hl,$4000", "ld de,sprite", "ld b,16", "ld a,(de)", "xor (hl)", "ld (hl),a", "inc de", "call next_line", "djnz draw", "ld a,2", "out ($FE),a", "ret"]
    static func code() -> Widget {
        moving(200, 84, 4) { c, w, h, t in
            back(c, w, h)
            let font = "Monospace 11px", each = 15.0
            for row in 0..<6 {
                let i = (Int(t / 0.8) + row) % lines.count, y = h / 2 + (Double(row) - 3) * each
                if row == 3 { c.paint(Paint(0.19, 0.82, 0.35)); c.rectangle(0, y, w, each); c.fill() }
                if i == 5 { c.color(1, 0.27, 0.23); c.circle(16, y + each / 2, radius: 4); c.fill() }
                c.color(1, 1, 1, 0.35); c.text(String(format: "%04X", 0x8000 + i * 3), x: 28, y: y, font: font)
                if row == 3 { c.color(0, 0, 0) } else { c.color(1, 1, 1, 0.85) }
                c.text(lines[i], x: 66, y: y, font: font)
            }
        }
    }
    /// Three machines, and a bit going along the wire between them.
    static func wire() -> Widget {
        moving(200, 84, 30) { c, w, h, t in
            back(c, w, h)
            let along = t.truncatingRemainder(dividingBy: 2) / 2, cyan = Paint(0.39, 0.82, 1)
            c.paint(cyan, 0.5); c.rectangle(w * 0.14, h * 0.72 - 1, w * 0.72, 2); c.fill()
            for (i, m) in ["48k", "plus", "128k"].enumerated() {
                let x = w * (0.14 + 0.36 * Double(i)), wide = min(72, w * 0.27)
                c.paint(cyan, 0.5); c.rectangle(x - 1, h * 0.52, 2, h * 0.2); c.fill()
                MachineArt.draw(c, m, min(max(4, x - wide / 2), w - wide - 4), h * 0.34 - 21, wide, 42)
            }
            let x = w * (0.14 + 0.72 * along)
            for r in [9.0, 7, 5] { c.paint(cyan, 0.2); c.circle(x, h * 0.72, radius: r); c.fill() }
            c.color(1, 1, 1); c.circle(x, h * 0.72, radius: 3.5); c.fill()
        }
    }
}

/// One of them, really running, with the sound off.
@MainActor
enum LiveScreen {
    static func make(_ model: String) -> Widget {
        var host: EmulatorHost?
        let d = moving(304, 234, 50) { c, w, h, _ in
            c.roundedRectangle(0, 0, w, h, radius: 18)
            c.shade((0, 0), (0, h), [(Paint(0.24, 0.24, 0.24), 1), (Paint(0.12, 0.12, 0.12), 1)])
            c.roundedRectangle(12, 12, w - 24, h - 24, radius: 10)
            c.clip()
            c.color(0, 0, 0); c.rectangle(0, 0, w, h); c.fill()
            if let i = host?.published.picture.image { c.image(PlatformImage(i), x: 12, y: 12, width: w - 24, height: h - 24) }
        }
        d.accessibleLabel("A television, showing the \(Model.named(model)?.name ?? "") as it starts up")
        d.onMap {
            guard host == nil, let c = try? AppSettings.makeComputer(model) else { return }
            _ = try? c.command("options", ["rewind": false])
            if let p = Included.all.first(where: { ($0.model ?? "48k") == model }), let u = p.url { _ = try? c.command("open", ["path": u.path, "model": model]) }
            host = EmulatorHost(c, sound: false)
        }
        d.onUnmap { host?.shutDown(); host = nil }
        return d
    }
}
