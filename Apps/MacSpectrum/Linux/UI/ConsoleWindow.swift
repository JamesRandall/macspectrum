import SinclairKit
import CGtk
import Foundation

/// A machine's window: the television, and what's along the top.
@MainActor
enum ConsoleWindow {
    static func make(_ m: Machine) -> Window {
        let w = Window(title: m.title, width: 960, height: 772), tv = Television(m)
        let over = Badges.over(tv.area, m)
        over.onDropFiles { u, _, _ in
            guard let f = u.first(where: Machine.canOpen) else { return false }
            m.open(f)
            return true
        }
        let title = WindowTitle(App.name), view = ToolbarView(content: over).top(toolbar(w, m, title))
        w.content = view
        w.minimumSize(width: 480, height: 340)
        w.track { w.title = m.title; title.title = m.title; title.subtitle = subtitle(m) }
        w.object.onChange("fullscreened") { view.revealsTopBars = !w.isFullscreen }
        w.onActiveChanged { if $0 { Fleet.shared.bring(m) } }
        says(w, App.name, { m.error }) { m.error = nil }
        w.track { if m.showingTimeline { MainLoop.after(0) { RewindDialog.show(m, over: w) } } }
        MainLoop.after(0) { tv.area.grabFocus() }
        return w
    }

    private static func subtitle(_ m: Machine) -> String {
        var s = m.title == m.model.name ? [] : [m.model.name]
        if m.station != nil { s.append("On a network") }
        if m.controls?.keyboardJoystick ?? AppSettings.shared.keyboardJoystick { s.append("Joystick on the keyboard") }
        if m.fullSpeed { s.append(String(format: "%.1f× speed", m.speed)) }
        return s.joined(separator: " · ")
    }

    // MARK: Along the top

    // (What's here works the machine in front, and that's the one whose window's been clicked.)
    private static func toolbar(_ w: Window, _ m: Machine, _ title: WindowTitle) -> HeaderBar {
        let bar = HeaderBar(title: title)
        func button(_ icon: String, _ help: String, _ id: String) -> Button { Button(icon: icon).action("app." + id).tooltip(help) }
        func split(_ icon: String, _ help: String, _ id: String, _ entries: @escaping () -> [MenuEntry]) -> SplitButton {
            let b = SplitButton(icon: icon, menu: Menu(entries: [])) { Commands.run(id) }
            Commands.live(b, entries) { b.setMenu($0) }
            return b.tooltip(help)
        }
        let model = MenuButton(icon: "computer-symbolic").tooltip("Which computer this is")
        Commands.live(model, { Commands.models }) { model.menu = $0 }
        let open = split("document-open-symbolic", "Open a tape, disc or program", "open") { Commands.media }
        let pause = button("media-playback-pause-symbolic", "Pause", "pause")
        pause.track { pause.iconName = m.paused ? "media-playback-start-symbolic" : "media-playback-pause-symbolic"; pause.tooltip(m.paused ? "Resume" : "Pause") }
        let speed = ToggleButton(icon: "media-seek-forward-symbolic").action("app.speed").tooltip("Run as fast as possible")
        let joystick = ToggleButton(icon: "applications-games-symbolic").action("app.joystick").tooltip("Make the arrow keys and the space bar the joystick")
        let rewind = split("media-seek-backward-symbolic", "Go back 5 seconds", "back-5") { Commands.rewind }
        rewind.track { rewind.isEnabled = m.isOn && AppSettings.shared.rewindEnabled }
        let state = split("document-save-symbolic", "Save where you are", "quick-save") { Commands.states }
        state.track { state.isEnabled = m.isOn }
        let library = button("view-grid-symbolic", "The Game Library", "library"), reset = button("view-refresh-symbolic", "Start again", "reset")
        let keyboard = button("input-keyboard-symbolic", "A picture of the keyboard, with what each key types", "keyboard")
        let hardware = button("network-wired-symbolic", "What’s plugged in", "hardware"), camera = button("camera-photo-symbolic", "Save a screenshot", "screenshot")
        for b in [library, model, open, reset, rewind, pause, speed, joystick, keyboard, hardware] as [Widget] { bar.start(b) }
        bar.end(Commands.menuButton())
        bar.end(lights(m))
        bar.end(state)
        bar.end(camera)
        // (There isn't room for them all in a small window: the menu has them.)
        narrow(w, 900, [joystick, keyboard, hardware, camera])
        narrow(w, 700, [library, rewind, speed, state, reset])
        return bar
    }
    private static func narrow(_ w: Window, _ width: Int, _ hide: [Widget]) {
        guard let c = adw_breakpoint_condition_parse("max-width: \(width)px"), let b = adw_breakpoint_new(c) else { return }
        let o = GObjectRef(b)
        // (All those that are for a wider one, as only one of them's ever in force.)
        o.on("apply") { hide.forEach { $0.isVisible = false }; if width < 900 { hidden(w)?.forEach { $0.isVisible = false } } }
        o.on("unapply") { hide.forEach { $0.isVisible = true }; if width < 900 { hidden(w)?.forEach { $0.isVisible = true } } }
        if width >= 900 { wide[ObjectIdentifier(w)] = hide; w.onDestroy { [id = ObjectIdentifier(w)] in wide[id] = nil } }
        adw_application_window_add_breakpoint(cast(w.widget), b)
    }
    private static var wide: [ObjectIdentifier: [Widget]] = [:]
    private static func hidden(_ w: Window) -> [Widget]? { wide[ObjectIdentifier(w)] }

    private static func lights(_ m: Machine) -> Widget {
        let b = Box(.horizontal, spacing: 4).align(vertical: GTK_ALIGN_CENTER)
        b.append(agentLight())
        let green = Paint(0.2, 0.82, 0.35), red = Paint(1, 0.27, 0.23), orange = Paint(1, 0.6, 0.1), cyan = Paint(0.2, 0.75, 1)
        let tape = Button(child: bulb({ "TAPE" }, { m.lights.contains(.recording) ? red : green }) { m.lights.contains(.tape) }) { Windows.open(.tape) }.style("flat", "bulb").tooltip("The tape deck")
        tape.track { tape.isVisible = m.model.family != .ql }
        b.append(tape)
        for d in 0..<2 {
            let on = { m.lights.contains(d == 0 ? .driveA : .driveB) }
            let x = Button(child: bulb({ m.model.id == "plus3" ? "DISC \(d == 0 ? "A" : "B")" : m.model.family == .ql ? "MDV\(d + 1)" : "DRIVE \(d + 1)" }, { m.lights.contains(.writing) ? orange : red }, on)) { Windows.open(.drives) }.style("flat", "bulb")
            x.track {
                x.isVisible = on() || m.drives[d] != nil || m.model.family == .ql || m.model.id == "plus3" && d == 0
                x.tooltip("What’s in \(m.driveName(d).lowercased())")
            }
            b.append(x)
        }
        let net = bulb({ "NET" }, { cyan }) { m.lights.contains(.network) }
        net.track { net.isVisible = m.network != nil || m.lights.contains(.network) }
        b.append(net)
        return b
    }
    static func bulb(_ name: @escaping () -> String, _ colour: @escaping () -> Paint, _ on: @escaping () -> Bool) -> Box {
        weak var me: DrawingArea?
        let d = DrawingArea(width: 11, height: 11) { c, w, h in
            let lit = on()
            if lit { c.paint(colour(), 0.3); c.circle(Double(w) / 2, Double(h) / 2, radius: 5.5); c.fill(); c.paint(colour()) } else if let me { c.foreground(of: me, alpha: 0.25) }
            c.circle(Double(w) / 2, Double(h) / 2, radius: 3.5)
            c.fill()
        }
        me = d
        d.align(horizontal: GTK_ALIGN_CENTER)
        let l = Label(name(), style: "light-label"), b = Box(.vertical, spacing: 1) { d; l }.align(vertical: GTK_ALIGN_CENTER)
        b.track { l.text = name(); _ = colour(); b.accessibleLabel("\(name()) light \(on() ? "on" : "off")"); d.queueDraw() }
        return b
    }
    /// An agent's attached; and it's lit while it's doing something.
    private static func agentLight() -> Widget {
        let log = AgentLog.shared, b = Button(child: bulb({ "MCP" }, { Paint(0.2, 0.82, 0.35) }) { AgentLog.shared.callsRunning > 0 }) { Windows.open(.agentLog) }.style("flat", "bulb")
        b.track {
            b.isVisible = log.connections > 0
            b.tooltip(log.connections == 1 ? "An AI agent is attached (click for the activity log)" : "\(log.connections) AI agents are attached (click for the activity log)")
        }
        return b
    }

    /// The window at so many times the picture.
    static func size(_ n: Double) {
        let m = Fleet.shared.front
        guard let w = Windows.existing(m), let area = m.renderer?.area, !w.isFullscreen, let p = m.host?.published.picture else { return }
        let lines = Double(p.height > 300 ? p.height / 2 : p.height), extra = w.height - area.height
        w.setDefaultSize(width: Int32(max(480, (lines * p.shape * n).rounded())), height: Int32(lines * n) + extra)
    }
    static func toggleFullScreen() { if let w = Windows.existing(Fleet.shared.front) { w.isFullscreen.toggle() } }
}

/// What's said over the picture: paused, loading, and passing messages.
@MainActor
enum Badges {
    static func over(_ screen: Widget, _ m: Machine) -> Overlay {
        let paused = Button { m.stopReason == nil ? m.resume() : Windows.open(.debugger) }.style("badge", "flat").align(horizontal: GTK_ALIGN_START, vertical: GTK_ALIGN_START).margin(14)
        let hurry = Label("", style: "badge", "numeric").align(horizontal: GTK_ALIGN_START, vertical: GTK_ALIGN_START).margin(14).canTarget(false)
        let notice = Label("", style: "badge").align(horizontal: GTK_ALIGN_CENTER, vertical: GTK_ALIGN_END).margin(bottom: 24).canTarget(false)
        let over = Overlay(screen) { paused; hurry; notice }
        over.style("screen")
        over.track {
            screen.accessibleLabel("The \(m.station ?? m.model.name)’s screen")
            let still = m.stopReason != nil || m.paused
            paused.isVisible = m.isOn && still
            paused.label = m.stopReason ?? "Paused"
            hurry.isVisible = m.isOn && !still && m.hurrying
            hurry.text = m.lights.contains(.tape) ? "Loading, \(Int(max(1, m.speed)))× speed" : "Typing"
            notice.isVisible = m.notice != nil
            if let n = m.notice { notice.text = n }
        }
        return over
    }
}

extension Widget {
    /// In something that fills the space it's given, with a style.
    @MainActor func wrapped(_ style: String) -> Widget { Box(.vertical) { self.expand(vertical: true) }.expand().style(style) }
}

/// The last minute, as pictures to go back to.
@MainActor
enum RewindDialog {
    static func show(_ m: Machine, over w: Window) {
        let wasPaused = m.paused
        m.pause()
        Task { @MainActor in
            let size = Sinclair.thumbnailSize
            let r = try? await m.host?.answer({ s -> (UInt64, [(UInt64, [UInt32])]) in
                let n = (s.object("timeline")["snapshots"] as? [Any])?.count ?? 0
                return (s.now, (0..<n).map { let t = s.thumbnail($0); return (t.at, t.pixels) })
            })
            // (It may have been thought better of.)
            guard m.showingTimeline else { if !wasPaused { m.resume() }; return }
            let (now, all) = r ?? (0, []), hz = m.host?.published.hz ?? 1
            let shots = all.compactMap { s in CGImage.pixels(s.1, width: size.width, height: size.height).map { (at: s.0, image: $0) } }
            present(m, over: w, shots, now, hz, wasPaused)
        }
    }

    private static func present(_ m: Machine, over w: Window, _ shots: [(at: UInt64, image: CGImage)], _ now: UInt64, _ hz: Double, _ wasPaused: Bool) {
        let big = DotView(), when = Label("", style: "dim-label", "numeric")
        var chosen = max(0, shots.count - 1), went = false
        let step = max(1, shots.count / 12), strip = Box(.horizontal, spacing: 2).homogeneous()
        var little: [(Int, DrawingArea)] = []
        // (Whatever shape the picture was kept, it's a television's.)
        big.shape = 4 / 3 * Double(Sinclair.thumbnailSize.height) / Double(Sinclair.thumbnailSize.width)
        let slider = Scale(value: Double(chosen), range: 0...Double(max(1, shots.count - 1))) { pick(Int($0)) }.drawValue(false).accessibleLabel("When")
        func pick(_ n: Int) {
            guard shots.indices.contains(n) else { return }
            chosen = n
            big.show(shots[n].image)
            when.text = String(format: "%.1f seconds ago", Double(now - shots[n].at) / hz)
            little.forEach { $0.1.queueDraw() }
        }
        for n in stride(from: 0, to: shots.count, by: step) {
            let i = PlatformImage(shots[n].image)
            let d = DrawingArea(width: 44, height: 33) { c, w, h in
                // (With only a few, there's more room than they need.)
                let wide = min(Double(w), Double(h) * 4 / 3), tall = wide * 3 / 4, x = (Double(w) - wide) / 2, y = (Double(h) - tall) / 2
                c.image(i, x: x, y: y, width: wide, height: tall)
                if abs(n - chosen) < step / 2 + 1 { c.accent(); c.rectangle(x + 1, y + 1, wide - 2, tall - 2); c.stroke(width: 2) }
            }
            d.onClick { _, _, _ in slider.value = Double(n); pick(n) }
            little.append((n, d))
            strip.append(d)
        }
        big.area.size(width: 480, height: 360)
        pick(chosen)
        let go = Button("Go Back Here").style("suggested-action"), cancel = Button("Cancel")
        let content: Widget = shots.isEmpty ? StatusPage(icon: "media-seek-backward-symbolic", title: "Nothing to go back to yet", description: "Play for a moment first.")
            : Box(.vertical, spacing: 12) { big.area; strip; slider; when }.margin(horizontal: 18, vertical: 12)
        go.isEnabled = !shots.isEmpty
        let d = Dialog(title: "Rewind", content: ToolbarView(content: content).top(HeaderBar().showsWindowButtons(start: false, end: false).start(cancel).end(go)), width: 620)
        cancel.onClicked { d.close() }
        go.onClicked {
            went = true
            let at = shots[chosen].at
            m.host?.send { _ = try? $0.command("go_to", ["at": at]) }
            d.close()
        }
        d.onClosed {
            m.showingTimeline = false
            if went || !wasPaused { m.resume() }
        }
        d.defaultWidget(go)
        d.present(over: w)
        d.track { if !m.showingTimeline { d.close() } }
    }
}
