import SinclairKit
import SwiftUI

@main
struct MacSpectrumApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let first = LaunchScreen.atLaunch

    var body: some Scene {
        Window(WelcomeScreen.title, id: "welcome") { WelcomeScreen().modifier(WindowActions()) }
            .windowResizability(.contentSize).windowStyle(.hiddenTitleBar)
            .defaultLaunchBehavior(first == .welcome ? .presented : .suppressed).restorationBehavior(.disabled)
            .windowBackgroundDragBehavior(.enabled)
        WindowGroup("Machine", id: "console", for: UUID.self) { $id in ConsoleWindow(machine: Fleet.shared.adopt(id)).modifier(WindowActions()) } defaultValue: { UUID() }
            .defaultSize(width: 960, height: 772).defaultLaunchBehavior(.suppressed).restorationBehavior(.disabled)
            .commands { MachineCommands(); DebugCommands(); HelpCommands() }
        Window("Game Library", id: "library") { GameLibraryView().modifier(WindowActions()) }
            .defaultSize(width: 980, height: 700).defaultLaunchBehavior(first == .library ? .presented : .suppressed).restorationBehavior(.disabled)
        Window("Network Studio", id: "network") { NetworkStudioView().modifier(WindowActions()) }
            .defaultSize(width: 1180, height: 780).defaultLaunchBehavior(first == .network ? .presented : .suppressed).restorationBehavior(.disabled)
        tools
        Window("Guides", id: "guide") { GuideWindow() }.tool(960, 700)
        Settings { SettingsView() }
    }

    /// The windows that show whichever machine's in front.
    @SceneBuilder private var tools: some Scene {
        Window("Debugger", id: "debugger") { DebuggerWindow() }.tool(1140, 800)
        Window("Graphics", id: "graphics") { GraphicsView() }.tool(960, 620)
        Window("Tape Deck", id: "tape") { TapeWindow() }.tool(480, 660)
        Window("Drives", id: "drives") { DrivesWindow() }.tool(720, 480)
        Window("Print Centre", id: "printer") { PrintCentreWindow() }.tool(780, 720)
        Window("Hardware", id: "hardware") { HardwareView() }.tool(560, 640)
        Window("Keyboard", id: "keyboard") { KeyboardWindow() }.windowResizability(.contentSize).tool(860, 320)
        Window("Connect an AI Agent", id: "mcp-setup") { MCPSetupView() }.windowResizability(.contentSize).tool(600, 500)
        Window("Activity Log", id: "mcp-log") { AgentLogView() }.tool(820, 520)
        Window("What’s New", id: "whats-new") { WhatsNewView() }.tool(520, 560)
    }
}

private extension Scene {
    /// A window opened when it's wanted.
    func tool(_ w: CGFloat, _ h: CGFloat) -> some Scene {
        defaultSize(width: w, height: h).defaultLaunchBehavior(.suppressed).restorationBehavior(.disabled).commandsRemoved()
    }
}

/// Lets the rest of the app open windows.
struct WindowActions: ViewModifier {
    @Environment(\.openWindow) private var open
    @Environment(\.dismissWindow) private var dismiss
    func body(content: Content) -> some View { content.onAppear { Windows.adopt(open, dismiss) } }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private static var waiting: [URL] = []
    private static var isReady = false

    func applicationDidFinishLaunching(_ n: Notification) {
        // (A self-test stays out of the Dock and out of the way.)
        NSApp.setActivationPolicy(AppSettings.isSelfTest ? .accessory : .regular)
        NSWindow.allowsAutomaticWindowTabbing = false
        _ = Updates.shared
        WelcomeReturn.start()
        AppAgent.shared.start()
        // SwiftUI can leave out the first window when something else is in front.
        Task {
            try? await Task.sleep(for: .milliseconds(800))
            if !NSApp.windows.contains(where: { $0.isVisible && $0.styleMask.contains(.titled) }) { Self.openFirst() }
        }
        if WhatsNew.shouldShowOnLaunch() { Task { try? await Task.sleep(for: .milliseconds(500)); Windows.open(.whatsNew) } }
        #if DEBUG
        if AppSettings.isSelfTest, Screenshots.isOn { return Screenshots.start() }
        #endif
        if AppSettings.isSelfTest, ProcessInfo.processInfo.environment["MACSPECTRUM_AGENT_SOCKET"] == nil { SelfTest.start() }
    }
    func application(_ a: NSApplication, open urls: [URL]) {
        Self.waiting = urls
        if Self.isReady { Self.ready() }
    }
    /// Windows can be opened now.
    static func ready() {
        isReady = true
        let u = waiting
        waiting = []
        Task {
            if let n = u.first(where: { $0.pathExtension.lowercased() == NetworkSession.fileType }) {
                Windows.open(.network)
                NetworkSession.shared.open(n)
                Windows.close(.welcome)
            } else if let f = u.first(where: Machine.canOpen) {
                Fleet.shared.current.open(f)
                Windows.close(.welcome)
            } else if LaunchScreen.atLaunch == .console, Fleet.shared.machines.isEmpty { Fleet.shared.new() }
        }
    }
    func applicationShouldHandleReopen(_ s: NSApplication, hasVisibleWindows v: Bool) -> Bool {
        if !v { Self.openFirst() }
        return !v
    }
    private static func openFirst() {
        switch LaunchScreen.preference {
        case .welcome: Windows.open(.welcome)
        case .console: Windows.open(.console)
        case .library: Windows.open(.library)
        case .network: Windows.open(.network)
        }
    }
    func applicationWillTerminate(_ n: Notification) { for m in Fleet.shared.machines { m.switchOff() } }
}

private extension View {
    func key(_ c: Int, _ m: EventModifiers = []) -> some View { keyboardShortcut(KeyEquivalent(Character(UnicodeScalar(c)!)), modifiers: m) }
}

struct MachineCommands: Commands {
    @State private var fleet = Fleet.shared
    @State private var settings = AppSettings.shared
    @State private var network = NetworkSession.shared
    @Environment(\.openWindow) private var open
    @Environment(\.dismissWindow) private var dismiss
    private var machine: Machine { fleet.front }

    var body: some Commands {
        // (The menus are there even when no window is.)
        let _ = Windows.adopt(open, dismiss)
        CommandGroup(replacing: .appInfo) {
            Button("About MacSpectrum") { AboutPanel.show() }
            Button("Check for Updates…") { Updates.shared.check() }.disabled(!Updates.shared.isAvailable)
        }
        CommandGroup(replacing: .newItem) {
            Button("New Window") { fleet.new() }.keyboardShortcut("n")
            Menu("New") { ForEach(Model.all) { m in Button(m.name) { fleet.new(model: m.id) } } }
            Menu("New Network") { ForEach(NetworkTemplate.all) { t in Button(t.name) { Windows.open(.network); network.begin(t) } } }
            Divider()
            Button("Open…") { Machine.openFile() }.keyboardShortcut("o")
            Menu("Open Recent") {
                RecentItems()
                Divider()
                Button("Clear Menu") { settings.recent = [] }.disabled(settings.recent.isEmpty)
            }
            Button("Open Network…") { network.openFile() }
            Button("Game Library") { Windows.open(.library) }.keyboardShortcut("l")
            Divider()
            Button("Put In a Tape…") { machine.insertTape() }.keyboardShortcut("t").disabled(!machine.isOn)
            ForEach(0..<2) { d in Button("Put Something in \(machine.driveName(d))…") { machine.insertDrive(d) }.disabled(!machine.isOn) }
            Button("New Blank Disc or Cartridge…") { machine.newDisc(0) }.keyboardShortcut("n", modifiers: [.command, .shift]).disabled(!machine.isOn)
            Menu("Eject") {
                Button("Tape") { machine.deck("eject") }.disabled(machine.tape == nil)
                ForEach(0..<2) { d in Button(machine.driveName(d)) { machine.eject(d) }.disabled(machine.drives[d] == nil) }
            }.disabled(!machine.isOn)
        }
        CommandGroup(replacing: .saveItem) {
            Button("Close") { NSApp.keyWindow?.performClose(nil) }.keyboardShortcut("w")
            Button("Save Network") { network.save() }.disabled(!network.isOpen)
            Divider()
            Button("Quick Save") { machine.quickSave() }.keyboardShortcut("s").disabled(!machine.isOn)
            Button("Quick Load") { machine.quickLoad() }.keyboardShortcut("s", modifiers: [.command, .option]).disabled(!machine.isOn)
            Menu("States") { StateItems(machine: machine) }.disabled(!machine.isOn)
            Divider()
            Button("Save Screenshot") { machine.screenshot() }.keyboardShortcut("s", modifiers: [.command, .shift]).disabled(!machine.isOn)
            Button("Copy Screenshot") { machine.copyScreenshot() }.keyboardShortcut("c", modifiers: [.command, .shift]).disabled(!machine.isOn)
            Button(machine.recording == nil ? "Record Movie" : "Stop Recording") { machine.toggleRecording() }.keyboardShortcut("r", modifiers: [.command, .shift]).disabled(!machine.isOn)
        }
        CommandGroup(replacing: .pasteboard) {
            Button("Cut") { NSApp.sendAction(#selector(NSText.cut(_:)), to: nil, from: nil) }.keyboardShortcut("x")
            // (On a machine's window: the words on the screen, and typing.)
            Button("Copy") { NSApp.sendAction(#selector(NSText.copy(_:)), to: nil, from: nil) }.keyboardShortcut("c")
            Button("Paste") { NSApp.sendAction(#selector(NSText.paste(_:)), to: nil, from: nil) }.keyboardShortcut("v")
            Button("Select All") { NSApp.sendAction(#selector(NSText.selectAll(_:)), to: nil, from: nil) }.keyboardShortcut("a")
            Divider()
            Button("Stop Typing") { machine.stopTyping() }.disabled(!machine.isOn)
        }
        CommandGroup(before: .toolbar) {
            DisplayItems()
            Divider()
            Button("Actual Size") { size(1) }.keyboardShortcut("1").disabled(!machine.isOn)
            Button("Double Size") { size(2) }.keyboardShortcut("2").disabled(!machine.isOn)
            Button("Triple Size") { size(3) }.keyboardShortcut("3").disabled(!machine.isOn)
            Divider()
        }
        CommandMenu("Machine") {
            Menu("Model") { ModelItems(machine: machine) }
            Button("Hardware…") { Windows.open(.hardware) }.keyboardShortcut("e", modifiers: [.command, .option])
            Divider()
            Button(machine.paused ? "Resume" : "Pause") { machine.togglePause() }.keyboardShortcut("p").disabled(!machine.isOn)
            Toggle("Full Speed", isOn: Binding(get: { machine.fullSpeed }, set: { _ in machine.toggleSpeed() })).keyboardShortcut("f", modifiers: [.command, .option]).disabled(!machine.isOn)
            Button("Rewind 5 Seconds") { machine.rewind(5) }.keyboardShortcut("[").disabled(!machine.isOn || !settings.rewindEnabled)
            Button("Rewind Timeline…") { Windows.openMachine(machine); machine.showingTimeline = true }.keyboardShortcut("[", modifiers: [.command, .option]).disabled(!machine.isOn || !settings.rewindEnabled)
            Divider()
            Button("Reset") { machine.reset() }.keyboardShortcut("r").disabled(!machine.isOn)
            Button("Press the Red Button") { machine.pressButton() }.disabled(!machine.isOn || machine.model.family != .spectrum)
            Button("Power Cycle") { machine.powerCycle() }.keyboardShortcut("r", modifiers: [.command, .option]).disabled(!machine.isOn)
            Divider()
            Group {
                Button("Tape Deck") { Windows.open(.tape) }.keyboardShortcut("t", modifiers: [.command, .option])
                Button("Drives") { Windows.open(.drives) }.keyboardShortcut("i", modifiers: [.command, .shift])
                Button("Keyboard") { Windows.open(.keyboard) }.keyboardShortcut("k")
                Button("Print Centre") { Windows.open(.printer) }.keyboardShortcut("p", modifiers: [.command, .option])
            }
            Divider()
            Group {
                Toggle("Joystick on the Keyboard", isOn: Binding(get: { settings.keyboardJoystick }, set: { settings.keyboardJoystick = $0; InputCenter.shared.releaseKeys() })).keyboardShortcut("j")
                Picker("Mouse", selection: $settings.mouseMode) { ForEach(MouseMode.allCases) { Text($0.name).tag($0) } }
                Toggle("Load Tapes at Full Speed", isOn: Binding(get: { settings.fastTape }, set: { settings.fastTape = $0; machine.optionsChanged() }))
                Toggle("Mute", isOn: Binding(get: { settings.muted }, set: { settings.muted = $0; machine.applyVolume() })).keyboardShortcut("m", modifiers: [.command, .option])
            }
        }
    }

    /// The window at so many times the picture.
    private func size(_ n: CGFloat) {
        guard let w = machine.renderer.flatMap({ r in NSApp.windows.first { ($0.contentView.flatMap(ScreenMTKView.find))?.renderer === r } }), let p = machine.host?.published.picture else { return }
        let lines = CGFloat(p.height > 300 ? p.height / 2 : p.height)
        w.setContentSize(NSSize(width: (lines * p.shape * n).rounded(), height: lines * n + w.frame.height - w.contentLayoutRect.height))
    }
}

extension ScreenMTKView {
    static func find(_ v: NSView) -> ScreenMTKView? { v as? ScreenMTKView ?? v.subviews.lazy.compactMap(find).first }
}

struct DebugCommands: Commands {
    @State private var fleet = Fleet.shared
    private var machine: Machine { fleet.front }
    var body: some Commands {
        CommandMenu("Debug") {
            Button("Debugger") { Windows.open(.debugger) }.keyboardShortcut("d", modifiers: [.command, .option])
            Button("BASIC Program") { machine.debugger.showsBasic = true; Windows.open(.debugger) }.keyboardShortcut("b")
            Button("Graphics Finder") { Windows.open(.graphics) }.keyboardShortcut("g", modifiers: [.command, .option])
            Divider()
            Group {
                Button(machine.paused ? "Continue" : "Break") { machine.togglePause() }.keyboardShortcut("y", modifiers: [.command, .control])
                Button("Step Over") { machine.debugger.stepOver() }.key(NSF6FunctionKey)
                Button("Step Into") { machine.debugger.stepInto() }.key(NSF7FunctionKey)
                Button("Step Out") { machine.debugger.stepOut() }.key(NSF8FunctionKey)
                Menu("Step By") {
                    Button("Source Line") { machine.debugger.step("line_over") }
                    Button("Scanline") { machine.debugger.step("scanline") }
                    Button("Frame") { machine.debugger.step("frame") }.key(NSF9FunctionKey)
                    Button("Interrupt") { machine.debugger.step("interrupt") }
                }
                Divider()
                Button("Step Back") { machine.debugger.goBack("back") }.key(NSF7FunctionKey, .shift)
                Button("Run Backwards to Breakpoint") { machine.debugger.goBack("reverse_continue") }.key(NSF5FunctionKey, .shift)
                Divider()
                Button("Load Symbols…") { machine.debugger.loadSymbols() }
            }.disabled(!machine.isOn)
        }
        CommandMenu("MCP") {
            Button("Connect an AI Agent…") { Windows.open(.agentSetup) }
            Button("Activity Log") { Windows.open(.agentLog) }
        }
    }
}

struct HelpCommands: Commands {
    var body: some Commands {
        CommandGroup(replacing: .help) {
            Button("MacSpectrum Help") { Windows.guide() }.keyboardShortcut("?")
            Divider()
            ForEach(Guide.pages) { p in Button(p.title) { Windows.guide(p.id) } }
            Divider()
            Button("What’s New in MacSpectrum") { Windows.open(.whatsNew) }
        }
    }
}

struct ModelItems: View {
    let machine: Machine
    var body: some View {
        ForEach(Model.all) { m in
            Toggle(m.name, isOn: Binding(get: { machine.isOn && machine.model == m }, set: { _ in if machine.isOn { if machine.model != m { machine.change(to: m.id) } } else { Fleet.shared.new(model: m.id) } }))
            if m.id == "ts1000" || m.id == "plus3" { Divider() }
        }
    }
}

@MainActor
enum AboutPanel {
    static func show() {
        let centred = NSMutableParagraphStyle()
        centred.alignment = .center
        let a: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize), .paragraphStyle: centred, .foregroundColor: NSColor.secondaryLabelColor]
        let t = NSMutableAttributedString(string: "Every Sinclair computer, free under the GPL.\n\nThe computers’ ROMs are their owners’ copyright, and aren’t covered by the GPL. MacSpectrum isn’t connected with Sinclair Research, Amstrad or Sky.\n\n", attributes: a)
        t.append(NSAttributedString(string: "jamesdrandall.com", attributes: a.merging([.link: URL(string: "https://jamesdrandall.com")!]) { $1 }))
        NSApp.orderFrontStandardAboutPanel(options: [.credits: t])
        NSApp.activate()
    }
}
