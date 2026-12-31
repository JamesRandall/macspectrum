import SinclairKit
import CGtk
import Foundation

/// MacSpectrum on Linux: a GNOME app (GTK 4 and libadwaita), one at a time, so
/// files opened again go to the one that's running. (The Mac's is UI/MacSpectrumApp.swift.)
@MainActor
enum App {
    nonisolated static let name = "MacSpectrum", id = "com.accidentalfish.MacSpectrum", command = "macspectrum"
    static let repository = "JamesRandall/macspectrum"
    /// What the shortcuts have in place of the Mac's Command key.
    /// (Control's a key of the computers' own.)
    static let key = "<Alt>"
    static let about = "Every Sinclair computer, free under the GPL.\n\nThe computers’ ROMs are their owners’ copyright, and aren’t covered by the GPL. MacSpectrum isn’t connected with Sinclair Research, Amstrad or Sky."
    static let keywords = "ZX Spectrum Emulator"

    static func main() -> Int32 {
        MainLoop.install()
        let app = Application(id: AppSettings.isSelfTest ? id + ".SelfTest" : id)
        app.onStartup {
            app.followSystemAppearance()
            Styles.install()
            Commands.install()
            _ = InputCenter.shared
            AppAgent.shared.start()
            Updates.start()
        }
        app.onActivate {
            if let w = app.windows.first { gtk_window_present(w) } else { first() }
        }
        app.onOpen { urls in
            if let n = urls.first(where: { $0.pathExtension.lowercased() == NetworkSession.fileType }) {
                Windows.open(.network)
                NetworkSession.shared.open(n)
            } else if let f = urls.first(where: Machine.canOpen) {
                Fleet.shared.current.open(f)
            } else { return app.windows.isEmpty ? first() : () }
            Windows.close(.welcome)
        }
        app.onShutdown {
            // (The studio's is kept, as closing its window keeps it.)
            if !AppSettings.isSelfTest { NetworkSession.shared.putAway() }
            for m in Fleet.shared.machines { m.switchOff() }
            AppSettings.store.synchronize()
        }
        return app.run(CommandLine.arguments)
    }

    private static func first() {
        switch LaunchScreen.preference {
        case .welcome: Windows.open(.welcome)
        case .console: Windows.open(.console)
        case .library: Windows.open(.library)
        case .network: Windows.open(.network)
        }
        if WhatsNew.shouldShowOnLaunch() { MainLoop.after(0.5) { Windows.open(.whatsNew) } }
        if AppSettings.isSelfTest, ProcessInfo.processInfo.environment["MACSPECTRUM_AGENT_SOCKET"] == nil { SelfTest.start() }
    }
}

/// The app's windows, opened from anywhere: one of each, and one for each machine.
extension Windows {
    private static var there: [ID: Window] = [:], machines: [UUID: Window] = [:]
    static func existing(_ id: ID) -> Window? { there[id] }
    static func existing(_ m: Machine) -> Window? { machines[m.id] }
    private static var all: [Window] { Array(there.values) + Array(machines.values) }

    static func open(_ id: ID) {
        // (Whatever machine there is, or a new one.)
        if id == .console { return Fleet.shared.show() }
        if let w = there[id] { return w.present() }
        let w = make(id)
        there[id] = w
        settle(w, welcome: id == .welcome) { there[id] = nil }
    }
    static func guide(_ page: String = "getting-started") {
        open(.guide)
        GuideWindow.turn(to: page)
    }
    static func openMachine(_ m: Machine) {
        guard m !== Fleet.shared.idle else { return }
        if let w = machines[m.id] { return w.present() }
        m.switchOn()
        let w = ConsoleWindow.make(m)
        machines[m.id] = w
        settle(w) {
            machines[m.id] = nil
            // (On a network, it's still there without a window.)
            guard m.network == nil else { return }
            m.switchOff()
            Fleet.shared.remove(m)
        }
        Fleet.shared.bring(m)
    }
    static func closeMachine(_ m: Machine) { machines[m.id]?.close() }
    static func close(_ id: ID) { there[id]?.close() }

    private static func settle(_ w: Window, welcome: Bool = false, _ gone: @escaping @MainActor () -> Void) {
        Commands.shortcuts(w)
        w.onCloseRequest {
            // With the welcome screen as the opening screen, it's a place to come back to: closing the last other window brings it back.
            if !welcome, all.count == 1, LaunchScreen.preference == .welcome, !AppSettings.isSelfTest { open(.welcome) }
            return false
        }
        w.onDestroy(gone)
        w.onActiveChanged { _ in
            // (Going from one of its windows to another isn't leaving it.)
            MainLoop.after(0.2) {
                let away = !all.contains { $0.isActive }
                for m in Fleet.shared.machines { m.background(away) }
            }
        }
        w.present()
    }

    private static func make(_ id: ID) -> Window {
        switch id {
        case .welcome: WelcomeWindow.make()
        case .console: preconditionFailure("Machines have windows of their own.")
        case .library: LibraryWindow.make()
        case .tape: TapeWindow.make()
        case .drives: DrivesWindow.make()
        case .hardware: HardwareWindow.make()
        case .keyboard: KeyboardWindow.make()
        case .printer: PrintCentreWindow.make()
        case .debugger: DebuggerWindow.make()
        case .graphics: GraphicsWindow.make()
        case .guide: GuideWindow.make()
        case .network: NetworkStudio.make()
        case .agentSetup: AgentWindows.setup()
        case .agentLog: AgentWindows.log()
        case .whatsNew: WhatsNewWindow.make()
        }
    }
}

/// What's about whichever machine's in front: it's made again when another comes forward.
@MainActor
func aboutFront(_ make: @escaping @MainActor (Machine) -> Widget) -> Bin {
    let b = Bin().expand(), first = Fleet.shared.front
    var shown = first
    b.child = make(first)
    b.track { [weak b] in
        let m = Fleet.shared.front
        // (Not in here, where everything it looked at would be followed.)
        if m !== shown { shown = m; MainLoop.after(0) { if m === shown { b?.child = make(m) } } }
    }
    return b
}

/// Everything the menus and shortcuts do.
@MainActor
struct Command {
    let id: String, title: () -> String, keys: [String], on: () -> Bool, ticked: (() -> Bool)?, run: () -> Void
    init(_ id: String, _ title: @autoclosure @escaping () -> String, _ keys: String..., when on: @autoclosure @escaping () -> Bool = true, ticked: (() -> Bool)? = nil, _ run: @escaping () -> Void) {
        (self.id, self.title, self.keys, self.on, self.ticked, self.run) = (id, title, keys, on, ticked, run)
    }
    /// For a menu.
    var item: MenuEntry { MenuItem(title(), "app." + id, accel: keys.first) }
}

@MainActor
enum Commands {
    private static var m: Machine { Fleet.shared.front }
    private static var s: AppSettings { .shared }
    private static var net: NetworkSession { .shared }
    private static func cmd(_ k: String) -> String { App.key + k }
    private static func shift(_ k: String) -> String { App.key + "<Shift>" + k }
    private static func ctrl(_ k: String) -> String { App.key + "<Control>" + k }

    // (Alt's where the Mac has Command, Alt and Shift for Shift-Command, and Alt and Ctrl for Option-Command: but Ctrl+Alt+T and
    // Ctrl+Alt+D are the desktop's own, so those two are Alt+Shift.)
    static let all: [Command] = [
        Command("new", "New Window", cmd("n")) { Fleet.shared.new() },
        Command("open", "Open…", cmd("o")) { Machine.openFile() },
        Command("clear-recent", "Clear Menu", when: !s.recent.isEmpty) { s.recent = [] },
        Command("open-network", "Open Network…") { net.openFile() },
        Command("save-network", "Save Network", when: net.isOpen) { net.save() },
        Command("network", "Network Studio") { Windows.open(.network) },
        Command("library", "Game Library", cmd("l")) { Windows.open(.library) },
        Command("insert-tape", "Put In a Tape…", cmd("t"), when: m.isOn) { m.insertTape() },
        Command("insert-0", "Put Something in \(m.driveName(0))…", when: m.isOn) { m.insertDrive(0) },
        Command("insert-1", "Put Something in \(m.driveName(1))…", when: m.isOn) { m.insertDrive(1) },
        Command("new-disc", "New Blank Disc or Cartridge…", shift("n"), when: m.isOn) { m.newDisc(0) },
        Command("new-disc-1", "New Blank…", when: m.isOn) { m.newDisc(1) },
        Command("eject-tape", "Tape", when: m.isOn && m.tape != nil) { m.deck("eject") },
        Command("eject-0", m.driveName(0), when: m.isOn && m.drives[0] != nil) { m.eject(0) },
        Command("eject-1", m.driveName(1), when: m.isOn && m.drives[1] != nil) { m.eject(1) },
        Command("quick-save", "Quick Save", cmd("s"), when: m.isOn) { m.quickSave() },
        Command("quick-load", "Quick Load", ctrl("s"), when: m.isOn) { m.quickLoad() },
        Command("save-state", "Save State As…", when: m.isOn) { m.saveStateAs() },
        Command("save-snapshot", "Save Snapshot for Other Emulators…", when: m.isOn && m.model.family != .ql) { m.saveStateAs(snapshot: true) },
        Command("load-state", "Load State…", when: m.isOn) { m.loadStateFrom() },
        Command("screenshot", "Save Screenshot", shift("s"), when: m.isOn) { m.screenshot() },
        Command("copy-screenshot", "Copy Screenshot", shift("c"), when: m.isOn) { m.copyScreenshot() },
        Command("record", m.recording == nil ? "Record Movie" : "Stop Recording", shift("r"), when: m.isOn) { m.toggleRecording() },
        Command("copy", "Copy the Screen’s Text", cmd("c"), when: m.isOn) { m.copyText() },
        Command("paste", "Paste, as Typing", cmd("v"), when: m.isOn) { m.paste() },
        Command("stop-typing", "Stop Typing", when: m.isOn) { m.stopTyping() },
        Command("size-1", "Actual Size", cmd("1"), when: m.isOn) { ConsoleWindow.size(1) },
        Command("size-2", "Double Size", cmd("2"), when: m.isOn) { ConsoleWindow.size(2) },
        Command("size-3", "Triple Size", cmd("3"), when: m.isOn) { ConsoleWindow.size(3) },
        Command("full-screen", "Full Screen", "F11", when: m.isOn) { ConsoleWindow.toggleFullScreen() },
        Command("hardware", "Hardware…", ctrl("e")) { Windows.open(.hardware) },
        Command("pause", m.paused ? "Resume" : "Pause", cmd("p"), when: m.isOn) { m.togglePause() },
        Command("speed", "Full Speed", ctrl("f"), when: m.isOn, ticked: { m.fullSpeed }) { m.toggleSpeed() },
        Command("back-1", "Back 1 Second", when: m.isOn && s.rewindEnabled) { m.rewind(1) },
        Command("back-5", "Rewind 5 Seconds", cmd("bracketleft"), when: m.isOn && s.rewindEnabled) { m.rewind(5) },
        Command("back-30", "Back 30 Seconds", when: m.isOn && s.rewindEnabled) { m.rewind(30) },
        Command("timeline", "Rewind Timeline…", ctrl("bracketleft"), when: m.isOn && s.rewindEnabled) { Windows.openMachine(m); m.showingTimeline = true },
        Command("reset", "Reset", cmd("r"), when: m.isOn) { m.reset() },
        Command("button", "Press the Red Button", when: m.isOn && m.model.family == .spectrum) { m.pressButton() },
        Command("power", "Power Cycle", ctrl("r"), when: m.isOn) { m.powerCycle() },
        Command("tape", "Tape Deck", shift("t")) { Windows.open(.tape) },
        Command("drives", "Drives", shift("i")) { Windows.open(.drives) },
        Command("keyboard", "Keyboard", cmd("k")) { Windows.open(.keyboard) },
        Command("printer", "Print Centre", ctrl("p")) { Windows.open(.printer) },
        Command("joystick", "Joystick on the Keyboard", cmd("j"), ticked: { s.keyboardJoystick }) { s.keyboardJoystick.toggle(); InputCenter.shared.releaseKeys() },
        Command("fast-tape", "Load Tapes at Full Speed", ticked: { s.fastTape }) { s.fastTape.toggle(); m.optionsChanged() },
        Command("mute", "Mute", ctrl("m"), ticked: { s.muted }) { s.muted.toggle(); m.applyVolume() },
        Command("debugger", "Debugger", shift("d")) { Windows.open(.debugger) },
        Command("basic", "BASIC Program", cmd("b")) { m.debugger.showsBasic = true; Windows.open(.debugger) },
        Command("graphics", "Graphics Finder", ctrl("g")) { Windows.open(.graphics) },
        Command("break", m.paused ? "Continue" : "Break", ctrl("y"), when: m.isOn) { m.togglePause() },
        Command("step-over", "Step Over", "F6", when: m.isOn) { m.debugger.stepOver() },
        Command("step-into", "Step Into", "F7", when: m.isOn) { m.debugger.f7(back: false) },
        Command("step-out", "Step Out", "F8", when: m.isOn) { m.debugger.stepOut() },
        Command("step-line", "Source Line", when: m.isOn) { m.debugger.step("line_over") },
        Command("step-scanline", "Scanline", when: m.isOn) { m.debugger.step("scanline") },
        Command("step-frame", "Frame", "F9", when: m.isOn) { m.debugger.step("frame") },
        Command("step-interrupt", "Interrupt", when: m.isOn) { m.debugger.step("interrupt") },
        Command("step-back", "Step Back", "<Shift>F7", when: m.isOn) { m.debugger.f7(back: true) },
        Command("run-back", "Run Backwards to Breakpoint", "<Shift>F5", when: m.isOn) { m.debugger.shiftF5() },
        // (By the debugger's own names.)
        Command("step-source", "Next Source Line", when: m.isOn) { m.debugger.step("line_over") },
        Command("step-source-into", "Into Source Line", when: m.isOn) { m.debugger.step("line") },
        Command("step-basic", "Next BASIC Statement", when: m.isOn && m.debugger.basicLine > 0) { m.debugger.step("basic") },
        Command("load-symbols", "Load Symbols…", when: m.isOn) { m.debugger.loadSymbols() },
        Command("forget-symbols", "Forget Symbols", when: m.debugger.symbolCount > 0) { m.debugger.run("clear_symbols") },
        Command("connect-agent", "Connect an AI Agent…") { Windows.open(.agentSetup) },
        Command("agent-log", "Activity Log") { Windows.open(.agentLog) },
        Command("help", "\(App.name) Help", cmd("question")) { Windows.guide() },
        Command("welcome", "Welcome to \(App.name)") { Windows.open(.welcome) },
        Command("preferences", "Preferences", cmd("comma")) { SettingsWindow.show() },
        Command("shortcuts", "Keyboard Shortcuts") { ShortcutsWindow.show() },
        Command("whats-new", "What’s New in \(App.name)") { Windows.open(.whatsNew) },
        Command("check-updates", "Check for Updates…") { Updates.check() },
        Command("about", "About \(App.name)") { AboutWindow.show() },
        Command("quit", "Quit", cmd("q")) { Application.shared.quit() },
    ]
    private static let byID = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })
    static func item(_ id: String) -> MenuEntry { byID[id]!.item }
    static func items(_ ids: String...) -> [MenuEntry] { ids.map(item) }
    static func isOn(_ id: String) -> Bool { byID[id]!.on() }
    static func run(_ id: String) { byID[id]!.run() }
    /// Those the menus have on the Mac, so a computer's own function keys don't: F6 to F9, and Shift with F5 and F7.
    static func isDebuggers(_ code: UInt16, shift: Bool) -> Bool { [kVK_F6, kVK_F7, kVK_F8, kVK_F9].contains(Int(code)) || shift && Int(code) == kVK_F5 }

    static func install() {
        let map = OpaquePointer(Application.shared.app), object = Application.shared.object
        for c in all {
            let a = c.ticked.map { t in Action(toggle: c.id, isOn: t()) { _ in c.run() } } ?? Action(c.id) { c.run() }
            g_action_map_add_action(map, a.gAction)
            object.track { a.isEnabled = c.on(); if let t = c.ticked { a.isOn = t() } }
        }
        func choice(_ name: String, _ value: @escaping () -> String, _ set: @escaping (String) -> Void) {
            let a = Action(choice: name, value: value()) { if $0 != value() { set($0) } }
            g_action_map_add_action(map, a.gAction)
            object.track { a.value = value() }
        }
        choice("display", { s.displayStyle.rawValue }) { s.displayStyle = DisplayStyle(rawValue: $0) ?? .crt }
        choice("monitor", { s.monitor.rawValue }) { s.monitor = Monitor(rawValue: $0) ?? .colour }
        choice("mouse", { s.mouseMode.rawValue }) { s.mouseMode = MouseMode(rawValue: $0) ?? .off }
        choice("model", { m.isOn ? m.model.id : "" }) { if m.isOn { m.change(to: $0) } else { Fleet.shared.new(model: $0) } }
        // (The other sides of what's in.)
        choice("side-tape", { m.tape?.url.path ?? "" }) { m.insert(URL(fileURLWithPath: $0)) }
        for d in 0..<2 { choice("side-\(d)", { m.drives[d]?.url.path ?? "" }) { m.insert(URL(fileURLWithPath: $0), drive: d) } }
        for (name, run) in [
            ("open-path", { Fleet.shared.current.open(URL(fileURLWithPath: $0)) }),
            ("new-model", { Fleet.shared.new(model: $0) }),
            ("new-network", { id in if let t = NetworkTemplate.all.first(where: { $0.id == id }) { Windows.open(.network); net.begin(t) } }),
            ("load-save", { p in if let q = m.quickSaves.first(where: { $0.url.path == p }) { m.quickLoad(q) } }),
            ("guide", { Windows.guide($0) }),
        ] as [(String, @MainActor (String) -> Void)] {
            g_action_map_add_action(map, Action(about: name, run).gAction)
        }
    }

    /// They're each window's own, heard as a key comes back up from what has the keyboard: so that a text field keeps its own.
    static func shortcuts(_ w: Window) {
        w.shortcuts(all.filter { !$0.keys.isEmpty }.map { ("app." + $0.id, $0.keys) } + [("window.close", [cmd("w")])])
    }

    // MARK: Menus

    static var recent: [MenuEntry] { s.recent.prefix(10).map { MenuItem(GameLibrary.tidy((($0 as NSString).lastPathComponent as NSString).deletingPathExtension), "app.open-path", target: $0) } }
    static var models: [MenuEntry] {
        // (In three lots: the first of them, the Spectrums, and the QL.)
        [Family.zx81, .spectrum, .ql].map { f in MenuSection { for x in Model.all where x.family == f { MenuItem(x.name, "app.model", target: x.id) } } }
    }
    private static func sides(_ media: Machine.Media?, _ action: String) -> [MenuEntry] {
        m.otherSides(media).map { MenuItem($0.deletingPathExtension().lastPathComponent, "app." + action, target: $0.path) }
    }
    static var media: [MenuEntry] {
        _ = m.mediaNumber
        return [MenuSection { item("open") },
         MenuSection { item("insert-tape"); sides(m.tape, "side-tape"); MenuItem("Eject Tape", "app.eject-tape") },
         MenuSection { for d in 0..<2 { Submenu(m.driveName(d)) {
             MenuItem("Put Something In…", "app.insert-\(d)")
             MenuItem("New Blank…", d == 0 ? "app.new-disc" : "app.new-disc-1")
             sides(m.drives[d], "side-\(d)")
             MenuItem("Eject", "app.eject-\(d)")
         } } },
         MenuSection { recent }]
    }
    static var states: [MenuEntry] {
        _ = m.mediaNumber
        return [MenuSection { item("quick-save") },
         MenuSection("The Last Five") { for q in m.quickSaves.prefix(5) { MenuItem(q.date.formatted(date: .abbreviated, time: .standard), "app.load-save", target: q.url.path) } },
         MenuSection { items("save-state", "save-snapshot", "load-state") }]
    }
    static var rewind: [MenuEntry] { [MenuSection { MenuItem("Back 1 Second", "app.back-1"); MenuItem("Back 5 Seconds", "app.back-5"); MenuItem("Back 30 Seconds", "app.back-30") }, MenuSection { item("timeline") }] }
    static var display: [MenuEntry] {
        [MenuSection("Display") { for d in DisplayStyle.allCases { MenuItem(d.name, "app.display", target: d.rawValue) } },
         MenuSection { Submenu("Monitor") { for x in Monitor.allCases { MenuItem(x.name, "app.monitor", target: x.rawValue) } } },
         MenuSection { items("size-1", "size-2", "size-3", "full-screen") }]
    }
    /// The one behind the button with three lines.
    static var main: [MenuEntry] {
        [MenuSection {
             Submenu("File") {
                 MenuSection {
                     item("new")
                     Submenu("New") { for x in Model.all { MenuItem(x.name, "app.new-model", target: x.id) } }
                     Submenu("New Network") { for t in NetworkTemplate.all { MenuItem(t.name, "app.new-network", target: t.id) } }
                 }
                 MenuSection {
                     item("open")
                     Submenu("Open Recent") { MenuSection { recent }; MenuSection { item("clear-recent") } }
                     items("open-network", "save-network", "library", "network")
                 }
                 MenuSection { items("insert-tape", "insert-0", "insert-1", "new-disc"); Submenu("Eject") { items("eject-tape", "eject-0", "eject-1") } }
             }
             Submenu("States and Pictures") { MenuSection { items("quick-save", "quick-load"); Submenu("States") { states } }; MenuSection { items("screenshot", "copy-screenshot", "record") } }
             Submenu("Edit") { items("copy", "paste", "stop-typing") }
             Submenu("View") { display }
             Submenu("Machine") {
                 MenuSection { Submenu("Model") { models }; item("hardware") }
                 MenuSection { items("pause", "speed", "back-5", "timeline") }
                 MenuSection { items("reset", "button", "power") }
                 MenuSection { items("tape", "drives", "keyboard", "printer") }
                 MenuSection { item("joystick"); Submenu("Mouse") { for x in MouseMode.allCases { MenuItem(x.name, "app.mouse", target: x.rawValue) } }; items("fast-tape", "mute") }
             }
             Submenu("Debug") {
                 MenuSection { items("debugger", "basic", "graphics") }
                 MenuSection { items("break", "step-over", "step-into", "step-out"); Submenu("Step By") { items("step-line", "step-scanline", "step-frame", "step-interrupt") } }
                 MenuSection { items("step-back", "run-back") }
                 MenuSection { item("load-symbols") }
             }
             Submenu("MCP") { items("connect-agent", "agent-log") }
             Submenu("Help") {
                 MenuSection { item("help") }
                 MenuSection { for g in Guide.pages { MenuItem(g.title, "app.guide", target: g.id) } }
                 MenuSection { item("whats-new") }
             }
         },
         MenuSection { items("welcome", "preferences", "shortcuts") },
         MenuSection { items("check-updates", "about", "quit") }]
    }
    /// A menu that keeps up with what it says.
    static func live(_ w: Widget, _ entries: @escaping () -> [MenuEntry], _ put: @escaping (Menu) -> Void) {
        var old = ""
        w.track {
            let new = entries(), now = String(describing: new)
            if now != old { old = now; put(Menu(entries: new)) }
        }
    }
    /// The button with three lines.
    static func menuButton() -> MenuButton {
        let menu = MenuButton(icon: "open-menu-symbolic").primary().tooltip("Menu")
        live(menu, { main }) { menu.menu = $0 }
        return menu
    }
}

enum Styles {
    @MainActor static func install() {
        let css = """
        .screen { background: black; }
        .badge { background: alpha(black, 0.72); color: white; border-radius: 99px; padding: 8px 14px; font-weight: 600; }
        .count { background: alpha(currentColor, 0.12); border-radius: 99px; padding: 0 7px; }
        .new { background: @accent_bg_color; color: @accent_fg_color; border-radius: 99px; padding: 2px 8px; font-weight: 700; font-size: 80%; }
        .light-label { font-size: 6.5pt; font-weight: 600; opacity: 0.6; }
        .changed { color: @error_color; }
        .off { text-decoration: line-through; color: @error_color; }
        .bulb { min-width: 0; min-height: 0; padding: 3px 7px; border-radius: 99px; }
        .flag { min-width: 0; min-height: 0; padding: 3px 7px; font-family: monospace; font-weight: 700; font-size: 85%; }
        .flag:checked { background: @accent_bg_color; color: @accent_fg_color; }
        .mono { font-family: monospace; font-size: 95%; }
        .over { outline: 4px solid @accent_color; outline-offset: -8px; border-radius: 12px; }
        .dark-panel { color: white; background: linear-gradient(to bottom, #3d3d3d, #262626); }
        .deck-key { color: alpha(white, 0.85); background: #525252; border: 1px solid alpha(white, 0.12); border-radius: 6px; padding: 5px 0; min-height: 36px; }
        .deck-key:hover { background: #606060; } .deck-key:disabled { opacity: 0.45; }
        .deck-key.on { background: #1a1a1a; color: #34c759; border-color: alpha(#34c759, 0.6); } .deck-key.on.rec { color: #ff453a; border-color: alpha(#ff453a, 0.6); }
        .deck-name { font-size: 7pt; font-weight: 700; }
        .paper-back { background: shade(@window_bg_color, 0.88); }
        .guide-code { background: alpha(currentColor, 0.07); border-radius: 8px; padding: 12px; }
        .guide-quote { background: alpha(@accent_bg_color, 0.09); border-left: 4px solid @accent_bg_color; border-radius: 4px; padding: 12px; }
        .guide-page { font-size: 105%; }
        .plate { background: alpha(currentColor, 0.07); border-radius: 12px; padding: 18px; } .plate:hover { background: alpha(currentColor, 0.11); }
        .plain { font-weight: normal; }
        .cyan { color: #1aa8db; }
        .key-window { background: #171717; color: white; }
        window.home { color: white; background: #090909; }
        window.home headerbar { background: transparent; color: white; }
        .hero { font-size: 45pt; font-weight: 800; letter-spacing: -1.5px; }
        .home-card { background: #181818; border-radius: 10px; padding: 14px; border-top: 3px solid; }
        .home-card:hover { background: #212121; }
        .home-card.yellow { border-top-color: #ffd60a; } .home-card.green { border-top-color: #30d158; } .home-card.cyan-edge { border-top-color: #64d2ff; }
        .in-yellow { color: #ffd60a; } .in-green { color: #30d158; } .in-cyan { color: #64d2ff; } .in-purple { color: #bf5af2; } .in-red { color: #ff453a; } .in-blue { color: #0a84ff; }
        button.switch-on { background: #d61f26; color: white; }
        button.explore { background: #181818; border-radius: 8px; padding: 11px; } button.explore:hover { background: #292929; }
        button.rail { padding: 2px 0; }
        button.tile { padding: 6px; border-radius: 14px; }
        """
        let provider = gtk_css_provider_new()!
        gtk_css_provider_load_from_string(provider, css)
        gtk_style_context_add_provider_for_display(gdk_display_get_default(), OpaquePointer(provider), guint(GTK_STYLE_PROVIDER_PRIORITY_APPLICATION))
        if let u = Files.shared("icons", source: "Resources/Linux/icons") { gtk_icon_theme_add_search_path(gtk_icon_theme_get_for_display(gdk_display_get_default()), u.path) }
    }
}

/// A colour, for CSS and for Cairo.
struct Paint {
    let r: Double, g: Double, b: Double
    init(_ r: Double, _ g: Double, _ b: Double) { (self.r, self.g, self.b) = (r, g, b) }
    init(_ rgb: Int) { self.init(Double(rgb >> 16 & 255) / 255, Double(rgb >> 8 & 255) / 255, Double(rgb & 255) / 255) }
    init(hue: Double, saturation s: Double, brightness v: Double) {
        let f = { (n: Double) -> Double in let k = (n + hue * 6).truncatingRemainder(dividingBy: 6); return v - v * s * max(0, min(k, 4 - k, 1)) }
        self.init(f(5), f(3), f(1))
    }
    func css(_ a: Double) -> String { "rgba(\(Int(r * 255)), \(Int(g * 255)), \(Int(b * 255)), \(a))" }
}

/// MacSpectrum's own colours: the stripes across a Spectrum's corner.
enum Look {
    static let red = Paint(0.87, 0.10, 0.12), yellow = Paint(0.98, 0.84, 0.10), green = Paint(0.12, 0.68, 0.25), cyan = Paint(0.10, 0.66, 0.86)
    static let stripes = [red, yellow, green, cyan]
}

/// What comes with the app: installed in its share folder, or in the source tree.
enum Files {
    static let root: URL? = {
        // (Apps/MacSpectrum/Linux/App.swift.)
        let u = (0..<4).reduce(URL(fileURLWithPath: #filePath)) { u, _ in u.deletingLastPathComponent() }
        return FileManager.default.fileExists(atPath: u.appendingPathComponent("Package.swift").path) ? u : nil
    }()
    static let executable = URL(fileURLWithPath: "/proc/self/exe").resolvingSymlinksInPath()
    /// Beside the executable, as scripts/install-linux.sh has it.
    static let installed: URL? = {
        let u = executable.deletingLastPathComponent().appendingPathComponent("share")
        return FileManager.default.fileExists(atPath: u.appendingPathComponent("version").path) ? u : nil
    }()
    static func shared(_ name: String, source: String) -> URL? {
        [installed?.appendingPathComponent(name), installed == nil ? root?.appendingPathComponent(source) : nil].compactMap { $0 }.first { FileManager.default.fileExists(atPath: $0.path) }
    }
    static var version: String? {
        installed.flatMap { try? String(contentsOf: $0.appendingPathComponent("version"), encoding: .utf8) }?.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
