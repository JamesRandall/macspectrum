import SinclairKit
import SwiftUI

/// The first thing MacSpectrum shows (unless Settings says otherwise): the
/// machines along a rail by year, its four parts, and things worth trying.
struct WelcomeScreen: View {
    static let title = "Welcome to MacSpectrum"
    @AppStorage(LaunchScreen.key, store: AppSettings.store) private var launch = LaunchScreen.preference
    @State private var library = GameLibrary.shared
    @State private var chosen = Model.named(AppSettings.shared.model) ?? .standard
    @State private var unseen = WhatsNew.unseen

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            hero
            MachineRail(chosen: $chosen) { m in go { Fleet.shared.new(model: m.id) } }
            HStack(alignment: .top, spacing: 16) { libraryCard; debugCard; networkCard }.fixedSize(horizontal: false, vertical: true)
            explore
            footer
        }
        .padding(.horizontal, 40).padding(.top, 20).padding(.bottom, 16)
        .frame(width: 1080)
        .background(alignment: .topTrailing) {
            ZStack(alignment: .topTrailing) {
                Color(white: 0.035)
                RainbowStripe(width: 34).frame(width: 250, height: 250)
            }.ignoresSafeArea()
        }
        .preferredColorScheme(.dark)
        .dropDestination(for: URL.self) { urls, _ in
            guard let u = urls.first(where: Machine.canOpen) else { return false }
            go { Fleet.shared.current.open(u) }
            return true
        }
    }

    private func go(_ action: () -> Void) {
        action()
        Windows.close(.welcome)
    }

    // MARK: Hero

    private var hero: some View {
        HStack(alignment: .center, spacing: 36) {
            VStack(alignment: .leading, spacing: 12) {
                Text("MacSpectrum").font(.system(size: 60, weight: .bold)).tracking(-1.5).foregroundStyle(.white)
                Text("Every computer Sinclair made, from the ZX80 to the QL, on your Mac. Switch one on and type, load a tape, or take the whole thing apart while it runs.")
                    .font(.title3).foregroundStyle(.white.opacity(0.65)).fixedSize(horizontal: false, vertical: true).frame(maxWidth: 480, alignment: .leading)
                HStack(spacing: 10) {
                    Button { go { Fleet.shared.new(model: chosen.id) } } label: { Label("Switch On the \(Self.short(chosen))", systemImage: "power").frame(minWidth: 190) }
                        .buttonStyle(.borderedProminent).tint(.red).keyboardShortcut(.defaultAction).help("Open one in a window")
                    Button { Machine.openFile(); if Fleet.shared.front.isOn { go {} } } label: { Label("Open a File…", systemImage: "folder") }
                        .buttonStyle(.bordered).help("A tape, disc, cartridge, snapshot or program")
                    if let g = library.recent.first {
                        Button { go { Fleet.shared.current.play(g, resume: true) } } label: { Label("Continue \(g.title)", systemImage: "play.fill").lineLimit(1) }.buttonStyle(.bordered).help("Pick up where you left off")
                    }
                }.controlSize(.large).padding(.top, 6)
            }
            Spacer(minLength: 0)
            LiveScreen(model: chosen.id).id(chosen.id).frame(width: 280, height: 210).padding(.trailing, 70)
        }
    }
    static func short(_ m: Model) -> String { m.name.replacingOccurrences(of: "ZX Spectrum", with: "Spectrum").replacingOccurrences(of: "Sinclair QL", with: "QL").replacingOccurrences(of: "Timex Sinclair 1000", with: "TS1000") }

    // MARK: The parts

    private var libraryCard: some View {
        WelcomeCard(colour: .yellow, symbol: "books.vertical", title: "Game Library",
                    blurb: "Drag in your tapes, discs and snapshots, or a whole folder of them. They’re named, sorted and ready, on the right machine, with your last five saves of each.") { CoverFan() } actions: {
            Button { go { Windows.open(.library) } } label: { Text("Browse Games").frame(maxWidth: .infinity) }.buttonStyle(.bordered).controlSize(.large)
        }
    }
    private var debugCard: some View {
        WelcomeCard(colour: .green, symbol: "ladybug", title: "The Debugger",
                    blurb: "Step forwards, or backwards, through machine code or BASIC. Watch memory, find the sprites in it, and see what’s eating the frame.") { CodeArt() } actions: {
            Button { go { _ = Fleet.shared.current; Windows.open(.debugger) } } label: { Text("Open the Debugger").frame(maxWidth: .infinity) }.buttonStyle(.bordered).controlSize(.large)
        }
    }
    private var networkCard: some View {
        WelcomeCard(colour: .cyan, symbol: "point.3.connected.trianglepath.dotted", title: "Network Studio",
                    blurb: "Spectrums with Interface 1s on one wire, each running for real: pass a message, or send a class its lesson.") { WireArt() } actions: {
            Button { go { Windows.open(.network) } } label: { Text("Open the Studio").frame(maxWidth: .infinity) }.buttonStyle(.bordered).controlSize(.large)
        }
    }

    // MARK: Explore

    private var explore: some View {
        HStack(spacing: 12) {
            ExploreTile(symbol: "brain", colour: .purple, title: "Let an AI drive", detail: "Connect an agent with MCP") { Windows.open(.agentSetup) }
            ExploreTile(symbol: "memorychip", colour: .red, title: "Plug things in", detail: "Interfaces, printers, joysticks") { Windows.open(.hardware) }
            ExploreTile(symbol: "book", colour: .green, title: "Getting started", detail: "The guides") { Windows.guide() }
            ExploreTile(symbol: "gift", colour: .blue, title: "What’s new in \(WhatsNew.version)", detail: "Everything in this version", badge: unseen ? "New" : nil) {
                unseen = false
                Windows.open(.whatsNew)
            }
        }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            Text("When MacSpectrum opens, show").foregroundStyle(.secondary)
            Picker("When MacSpectrum opens, show", selection: $launch) { ForEach(LaunchScreen.allCases) { Text($0.title).tag($0) } }.labelsHidden().fixedSize()
            Spacer()
            Text("Window ▸ Welcome to MacSpectrum brings this back.").font(.callout).foregroundStyle(.tertiary)
        }
    }
}

// MARK: - The machines

/// The Sinclair machines in the order they came. Each is drawn in code.
private struct MachineRail: View {
    @Binding var chosen: Model
    let start: (Model) -> Void
    private let models = Model.all.sorted { ($0.year, $0.id == "ts1000" ? 1 : 0) < ($1.year, $1.id == "ts1000" ? 1 : 0) }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 0) {
                ForEach(Array(models.enumerated()), id: \.element.id) { i, m in
                    let on = m == chosen
                    Button { if on { start(m) } else { chosen = m } } label: {
                        VStack(spacing: 7) {
                            MachineArt(model: m).frame(width: 78, height: 44).opacity(on ? 1 : 0.62).scaleEffect(on ? 1.08 : 1)
                            // The rail itself, with a year where it changes.
                            ZStack {
                                Rectangle().fill(.white.opacity(0.22)).frame(height: 1.5)
                                Circle().fill(on ? Color.red : Color(white: 0.55)).frame(width: on ? 11 : 7, height: on ? 11 : 7)
                            }.frame(height: 12)
                            Text(i == 0 || models[i - 1].year != m.year ? String(m.year) : " ").font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                            Text(WelcomeScreen.short(m)).font(.caption.weight(on ? .bold : .regular)).foregroundStyle(on ? .white : .secondary).lineLimit(1).minimumScaleFactor(0.75)
                        }.frame(maxWidth: .infinity).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).help(on ? "Click again to switch it on" : m.about)
                    .accessibilityLabel("\(m.name), \(String(m.year))").accessibilityAddTraits(on ? .isSelected : [])
                    .simultaneousGesture(TapGesture(count: 2).onEnded { start(m) })
                }
            }
            Text(chosen.about).font(.callout).foregroundStyle(.white.opacity(0.7)).frame(maxWidth: .infinity, alignment: .center)
        }
        .animation(.snappy(duration: 0.2), value: chosen)
    }
}

/// A machine from the front, near enough: its case, and its keys.
struct MachineArt: View {
    let model: Model
    var body: some View {
        Canvas { g, size in
            let w = size.width, h = size.height
            func box(_ x: Double, _ y: Double, _ bw: Double, _ bh: Double, _ r: Double, _ c: Color) { g.fill(Path(roundedRect: CGRect(x: x * w, y: y * h, width: bw * w, height: bh * h), cornerRadius: r), with: .color(c)) }
            func keys(_ x: Double, _ y: Double, _ kw: Double, _ kh: Double, _ across: Int, _ down: Int, _ c: Color, gap: Double = 0.3) {
                let dx = kw / Double(across), dy = kh / Double(down)
                for j in 0..<down { for i in 0..<across { box(x + Double(i) * dx, y + Double(j) * dy, dx * (1 - gap), dy * (1 - gap), 1, c) } }
            }
            func stripe(_ x: Double, _ y: Double, _ s: Double) {
                for (i, c) in RainbowStripe.colours.enumerated() {
                    var p = Path()
                    let a = (x + Double(i) * s) * w
                    p.move(to: CGPoint(x: a + 0.09 * w, y: y * h)); p.addLine(to: CGPoint(x: a + 0.09 * w + s * w, y: y * h))
                    p.addLine(to: CGPoint(x: a + s * w, y: h * 0.98)); p.addLine(to: CGPoint(x: a, y: h * 0.98))
                    g.fill(p, with: .color(c))
                }
            }
            let black = Color(white: 0.13), dark = Color(white: 0.2), key = Color(white: 0.34)
            switch model.id {
            case "zx80":
                box(0.18, 0, 0.64, 1, 4, Color(white: 0.92)); box(0.24, 0.1, 0.52, 0.22, 2, Color(white: 0.8)); box(0.22, 0.5, 0.56, 0.42, 2, Color(red: 0.15, green: 0.35, blue: 0.62))
                keys(0.24, 0.55, 0.52, 0.36, 10, 4, .white.opacity(0.85))
            case "zx81", "ts1000":
                box(0.18, 0, 0.64, 1, 4, dark); box(0.22, 0.48, 0.56, 0.44, 2, black); keys(0.24, 0.53, 0.52, 0.36, 10, 4, Color(white: 0.72)); box(0.6, 0.2, 0.18, 0.08, 1, Color.red.opacity(model.id == "zx81" ? 0.8 : 0.4))
            case "16k", "48k":
                box(0.08, 0.05, 0.84, 0.92, 5, black); keys(0.14, 0.32, 0.72, 0.56, 10, 4, Color(red: 0.55, green: 0.6, blue: 0.65)); stripe(0.76, 0.62, 0.035)
            case "ql":
                box(0, 0.12, 1, 0.8, 3, black); keys(0.04, 0.36, 0.62, 0.48, 14, 5, key); box(0.7, 0.36, 0.13, 0.3, 1, Color(white: 0.05)); box(0.85, 0.36, 0.13, 0.3, 1, Color(white: 0.05)); box(0.71, 0.58, 0.11, 0.04, 0, .red)
            case "plus2":
                box(0, 0.12, 1, 0.8, 3, Color(white: 0.55)); keys(0.04, 0.38, 0.6, 0.46, 13, 5, Color(white: 0.22)); box(0.7, 0.36, 0.26, 0.42, 2, Color(white: 0.35)); box(0.73, 0.42, 0.2, 0.16, 1, Color(white: 0.12))
            case "plus2a", "plus3":
                box(0, 0.12, 1, 0.8, 3, black); keys(0.04, 0.38, 0.6, 0.46, 13, 5, key); box(0.7, 0.36, 0.26, 0.42, 2, dark)
                if model.id == "plus3" { box(0.73, 0.54, 0.2, 0.05, 0, .black); box(0.74, 0.66, 0.04, 0.05, 0, .red) } else { box(0.73, 0.42, 0.2, 0.16, 1, .black) }
            default:
                // The Spectrum+ and the 128, with its heatsink down the side.
                box(0, 0.1, model.id == "128k" ? 0.94 : 1, 0.84, 3, black); keys(0.06, 0.34, 0.84, 0.5, 13, 5, key); stripe(0.8, 0.12, 0.028)
                if model.id == "128k" { for i in 0..<7 { box(0.95, 0.12 + Double(i) * 0.115, 0.05, 0.07, 1, Color(white: 0.3)) } }
            }
        }.accessibilityHidden(true)
    }
}

/// Four colours across a corner.
struct RainbowStripe: View {
    static let colours = [Color(red: 0.87, green: 0.1, blue: 0.12), Color(red: 0.98, green: 0.84, blue: 0.1), Color(red: 0.12, green: 0.68, blue: 0.25), Color(red: 0.1, green: 0.66, blue: 0.86)]
    let width: Double
    var body: some View {
        Canvas { g, s in
            let d = width * 1.414
            for (i, c) in Self.colours.enumerated() {
                // Each a band from the top edge to the right-hand one.
                let a = s.width - d * Double(4 - i) - d * 0.8, b = a + d
                var p = Path()
                p.move(to: CGPoint(x: a, y: 0)); p.addLine(to: CGPoint(x: b, y: 0)); p.addLine(to: CGPoint(x: s.width, y: s.width - b)); p.addLine(to: CGPoint(x: s.width, y: s.width - a))
                g.fill(p, with: .color(c))
            }
        }.accessibilityHidden(true)
    }
}

// MARK: - Pieces

private struct WelcomeCard<Art: View, Actions: View>: View {
    let colour: Color, symbol: String, title: String, blurb: String
    @ViewBuilder var art: Art
    @ViewBuilder var actions: Actions
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            art.frame(height: 84).frame(maxWidth: .infinity).clipShape(RoundedRectangle(cornerRadius: 6))
            HStack(spacing: 8) {
                Image(systemName: symbol).foregroundStyle(colour)
                Text(title).font(.title3.weight(.bold))
            }
            Text(blurb).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            actions
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background { RoundedRectangle(cornerRadius: 10).fill(Color(white: hovering ? 0.13 : 0.095)) }
        .overlay(alignment: .top) { UnevenRoundedRectangle(topLeadingRadius: 10, topTrailingRadius: 10).fill(colour).frame(height: 3).opacity(hovering ? 1 : 0.75) }
        .animation(.snappy(duration: 0.2), value: hovering)
        .onHover { hovering = $0 }
    }
}

private struct ExploreTile: View {
    let symbol: String, colour: Color, title: String, detail: String
    var badge: String?
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: symbol).font(.title3).foregroundStyle(colour).frame(width: 26)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.callout.weight(.semibold)).lineLimit(1)
                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let badge { Text(badge).font(.caption.weight(.bold)).padding(.horizontal, 7).padding(.vertical, 3).background(colour, in: Capsule()) }
            }
            .padding(11).frame(maxWidth: .infinity)
            .background(Color(white: hovering ? 0.16 : 0.095), in: RoundedRectangle(cornerRadius: 8))
            .contentShape(RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

/// Some covers, fanned out: the user's own, or the Classics'.
private struct CoverFan: View {
    @State private var library = GameLibrary.shared
    var body: some View {
        ZStack {
            Color(white: 0.06)
            let mine = library.games.filter { library.cover($0) != nil }.prefix(5)
            ForEach(0..<5) { i in
                let place = Double(i) - 2
                Group { if mine.count >= 5 { CoverView(game: mine[i]) } else { DrawnCover(classic: Classic.all[[20, 6, 0, 2, 9][i]]) } }
                    .frame(width: 60, height: 75)
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                    .shadow(color: .black.opacity(0.5), radius: 6, y: 3)
                    .rotationEffect(.degrees(place * 9), anchor: .bottom)
                    .offset(x: place * 40, y: abs(place) * 6 + 8)
                    .zIndex(-abs(place))
            }
        }.accessibilityHidden(true)
    }
}

/// Code scrolling past a breakpoint.
private struct CodeArt: View {
    static let code = ["ld hl,$4000", "ld de,sprite", "ld b,16", "ld a,(de)", "xor (hl)", "ld (hl),a", "inc de", "call next_line", "djnz draw", "ld a,2", "out ($FE),a", "ret"]
    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.8)) { c in
            let n = Int(c.date.timeIntervalSinceReferenceDate / 0.8)
            ZStack(alignment: .leading) {
                Color(white: 0.06)
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(0..<6) { row in
                        let i = (n + row) % Self.code.count
                        HStack(spacing: 8) {
                            Circle().fill(i == 5 ? Color.red : .clear).frame(width: 8, height: 8)
                            Text(String(format: "%04X", 0x8000 + i * 3)).foregroundStyle(.white.opacity(0.35))
                            Text(Self.code[i]).foregroundStyle(row == 3 ? Color.black : .white.opacity(0.85))
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 12)
                        .background(row == 3 ? Color.green : .clear)
                    }
                }.font(.system(size: 11, weight: .medium, design: .monospaced))
            }
        }.accessibilityHidden(true)
    }
}

/// Three machines, and a bit going along the wire between them.
private struct WireArt: View {
    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30)) { c in
            let t = c.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 2) / 2
            GeometryReader { g in
                let w = g.size.width, h = g.size.height
                ZStack {
                    Color(white: 0.06)
                    Rectangle().fill(.cyan.opacity(0.5)).frame(width: w * 0.72, height: 2).position(x: w / 2, y: h * 0.72)
                    ForEach(0..<3) { i in
                        let x = w * (0.14 + 0.36 * Double(i))
                        Rectangle().fill(.cyan.opacity(0.5)).frame(width: 2, height: h * 0.2).position(x: x, y: h * 0.62)
                        MachineArt(model: .named(["48k", "plus", "128k"][i]) ?? .standard).frame(width: 72, height: 42).position(x: x, y: h * 0.34)
                    }
                    Circle().fill(.white).frame(width: 7, height: 7).shadow(color: .cyan, radius: 5).position(x: w * (0.14 + 0.72 * t), y: h * 0.72)
                }
            }
        }.accessibilityHidden(true)
    }
}

/// One of them, really running, with the sound off.
struct LiveScreen: View {
    let model: String
    @State private var host: EmulatorHost?

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 50)) { _ in
            if let i = host?.published.picture.image { Image(decorative: i, scale: 1).resizable().interpolation(.medium) } else { Color.black }
        }
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 18).fill(LinearGradient(colors: [Color(white: 0.24), Color(white: 0.12)], startPoint: .top, endPoint: .bottom)).shadow(color: .black.opacity(0.7), radius: 16, y: 8))
        .accessibilityElement()
        .accessibilityLabel("A television, showing the \(Model.named(model)?.name ?? "") as it starts up")
        .onAppear {
            guard host == nil, let c = try? AppSettings.makeComputer(model) else { return }
            _ = try? c.command("options", ["rewind": false])
            if let p = Included.all.first(where: { ($0.model ?? "48k") == model }), let u = p.url { _ = try? c.command("open", ["path": u.path, "model": model]) }
            host = EmulatorHost(c, sound: false)
        }
        .onDisappear { host?.shutDown(); host = nil }
    }
}

/// What MacSpectrum shows when it opens.
enum LaunchScreen: String, CaseIterable, Identifiable {
    case welcome, console, library, network
    var id: String { rawValue }
    static let key = "launchScreen"
    var title: String {
        switch self {
        case .welcome: "The Welcome Screen"
        case .console: "A Computer"
        case .library: "The Game Library"
        case .network: "The Network Studio"
        }
    }
    static var preference: LaunchScreen { AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome }
    nonisolated static let atLaunch: LaunchScreen = AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome
}

/// With the welcome screen as the opening screen, MacSpectrum's a place to
/// come back to: closing the last other window brings it back, and closing
/// that quits.
@MainActor
enum WelcomeReturn {
    static func start() {
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
            let title = (note.object as? NSWindow)?.title
            MainActor.assumeIsolated {
                guard LaunchScreen.preference == .welcome, !AppSettings.isSelfTest else { return }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(400))
                    guard !NSApp.windows.contains(where: { $0.isVisible && !($0 is NSPanel) && $0.styleMask.contains(.titled) }) else { return }
                    if title == WelcomeScreen.title { NSApp.terminate(nil) } else { Windows.open(.welcome) }
                }
            }
        }
    }
}
