import SinclairKit
import SwiftUI

/// A machine's window: the television, and the toolbar.
struct ConsoleWindow: View {
    @Bindable var machine: Machine

    var body: some View {
        ZStack {
            Color.black
            ScreenView(machine: machine)
                .opacity(machine.isOn ? 1 : 0)
                .accessibilityLabel("The \(machine.model.name)’s screen")
            MachineBadges(machine: machine)
        }
        .animation(.easeOut(duration: 0.2), value: machine.notice)
        .frame(minWidth: 480, minHeight: 340)
        .navigationTitle(machine.title)
        .navigationSubtitle(subtitle)
        .toolbar(id: "machine") { ConsoleToolbar(machine: machine) }
        .sheet(isPresented: $machine.showingTimeline) { RewindSheet(machine: machine) }
        .alert("MacSpectrum", isPresented: Binding(get: { machine.error != nil }, set: { if !$0 { machine.error = nil } })) { Button("OK") {} } message: { Text(machine.error ?? "") }
        .onAppear { machine.switchOn(); Fleet.shared.bring(machine) }
        .onDisappear {
            // (On a network, it's still there without a window.)
            guard machine.network == nil else { return }
            machine.switchOff()
            Fleet.shared.remove(machine)
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in machine.background(true) }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in machine.background(false) }
    }

    private var subtitle: String {
        let h = AppSettings.shared
        var s = machine.title == machine.model.name ? [] : [machine.model.name]
        if machine.station != nil { s.append("On a network") }
        if machine.controls?.keyboardJoystick ?? h.keyboardJoystick { s.append("Joystick on the keyboard") }
        if machine.fullSpeed { s.append("\(machine.speed.formatted(.number.precision(.fractionLength(1))))× speed") }
        return s.joined(separator: " · ")
    }
}

/// What's said over the picture: paused, loading, and passing messages.
struct MachineBadges: View {
    let machine: Machine
    var body: some View {
        ZStack {
            if machine.stopReason != nil || machine.paused { pausedBadge } else if machine.hurrying { hurryBadge }
            if let n = machine.notice {
                Text(n)
                    .font(.headline)
                    .padding(.horizontal, 16).padding(.vertical, 9)
                    .glassEffect()
                    .frame(maxHeight: .infinity, alignment: .bottom)
                    .padding(.bottom, 24)
                    .transition(.opacity)
            }
        }
    }

    private var pausedBadge: some View {
        Button { machine.stopReason == nil ? machine.resume() : Windows.open(.debugger) } label: {
            Label(machine.stopReason ?? "Paused", systemImage: machine.stopReason == nil ? "pause.fill" : "ladybug.fill")
                .font(.callout.weight(.semibold)).lineLimit(1)
                .padding(.horizontal, 14).padding(.vertical, 8)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive())
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .padding(14)
    }

    private var hurryBadge: some View {
        Label(machine.lights.contains(.tape) ? "Loading, \(Int(max(1, machine.speed)))× speed" : "Typing", systemImage: machine.lights.contains(.tape) ? "recordingtape" : "keyboard")
            .font(.callout.weight(.semibold)).monospacedDigit()
            .padding(.horizontal, 14).padding(.vertical, 8)
            .glassEffect()
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .padding(14)
            .allowsHitTesting(false)
    }
}

struct ConsoleToolbar: CustomizableToolbarContent {
    let machine: Machine

    var body: some CustomizableToolbarContent {
        ToolbarItem(id: "library", placement: .navigation) {
            Button { Windows.open(.library) } label: { Label("Library", systemImage: "books.vertical") }.help("The Game Library")
        }
        ToolbarItem(id: "model") {
            Menu { ModelItems(machine: machine) } label: { Label("Model", systemImage: "desktopcomputer") }.help("Which computer this is")
        }
        ToolbarItem(id: "open") {
            Menu { MediaItems(machine: machine) } label: { Label("Open", systemImage: "recordingtape") } primaryAction: { Machine.openFile() }
                .help("Open a tape, disc or program; hold for more")
        }
        ToolbarItem(id: "reset") {
            Button { machine.reset() } label: { Label("Reset", systemImage: "arrow.counterclockwise") }.help("Start again")
        }
        ToolbarItem(id: "power", showsByDefault: false) {
            Button { machine.powerCycle() } label: { Label("Power Cycle", systemImage: "power") }.help("Switch off and on again")
        }
        ToolbarItem(id: "rewind") {
            Menu {
                ForEach([1.0, 5, 30], id: \.self) { s in Button("Back \(Int(s)) Second\(s == 1 ? "" : "s")") { machine.rewind(s) } }
                Divider()
                Button("Timeline…") { machine.showingTimeline = true }
            } label: { Label("Rewind", systemImage: "backward.fill") } primaryAction: { machine.rewind(5) }
                .disabled(!AppSettings.shared.rewindEnabled)
                .help("Go back 5 seconds; hold for more")
        }
        ToolbarItem(id: "pause") {
            Button { machine.togglePause() } label: { Label(machine.paused ? "Resume" : "Pause", systemImage: machine.paused ? "play.fill" : "pause.fill") }
                .help(machine.paused ? "Resume" : "Pause")
        }
        ToolbarItem(id: "speed") {
            Toggle(isOn: Binding(get: { machine.fullSpeed }, set: { _ in machine.toggleSpeed() })) { Label("Full Speed", systemImage: "hare") }.help("Run as fast as possible")
        }
        ToolbarItem(id: "joystick") {
            Toggle(isOn: Binding(get: { AppSettings.shared.keyboardJoystick }, set: { AppSettings.shared.keyboardJoystick = $0; InputCenter.shared.releaseKeys() })) { Label("Joystick", systemImage: "gamecontroller") }
                .help("Make the arrow keys and the space bar the joystick")
        }
        ToolbarItem(id: "keyboard") {
            Button { Windows.open(.keyboard) } label: { Label("Keyboard", systemImage: "keyboard") }.help("A picture of the keyboard, with what each key types")
        }
        ToolbarItem(id: "hardware") {
            Button { Windows.open(.hardware) } label: { Label("Hardware", systemImage: "memorychip") }.help("What’s plugged in")
        }
        ToolbarItem(id: "mute", showsByDefault: false) {
            Toggle(isOn: Binding(get: { AppSettings.shared.muted }, set: { AppSettings.shared.muted = $0; machine.applyVolume() })) {
                Label("Mute", systemImage: AppSettings.shared.muted ? "speaker.slash" : "speaker.wave.2")
            }.help("Mute the sound")
        }
        ToolbarItem(id: "screenshot") {
            Button { machine.screenshot() } label: { Label("Screenshot", systemImage: "camera") }.help("Save a screenshot")
        }
        ToolbarItem(id: "record", showsByDefault: false) {
            Button { machine.toggleRecording() } label: {
                Label(machine.recording == nil ? "Record" : "Stop Recording", systemImage: machine.recording == nil ? "record.circle" : "stop.circle.fill")
                    .foregroundStyle(machine.recording == nil ? Color.primary : Color.red)
            }.help(machine.recording == nil ? "Record a movie" : "Stop recording")
        }
        ToolbarItem(id: "state") {
            Menu { StateItems(machine: machine) } label: { Label("Save State", systemImage: "square.and.arrow.down.on.square") } primaryAction: { machine.quickSave() }
                .help("Save where you are; hold for more")
        }
        ToolbarItem(id: "display", showsByDefault: false) {
            Menu { DisplayItems() } label: { Label("Display", systemImage: "tv") }.help("Display style")
        }
        ToolbarItem(id: "basic", showsByDefault: false) {
            Button { machine.debugger.showsBasic = true; Windows.open(.debugger) } label: { Label("BASIC", systemImage: "text.alignleft") }.help("The BASIC program, to read and change")
        }
        ToolbarItem(id: "debugger", showsByDefault: false) {
            Button { Windows.open(.debugger) } label: { Label("Debugger", systemImage: "ladybug") }.help("Open the debugger")
        }
        ToolbarItem(id: "lights", placement: .primaryAction) {
            HStack(spacing: 10) {
                AgentLight()
                if machine.model.family != .ql { Button { Windows.open(.tape) } label: { Light(label: "TAPE", on: machine.lights.contains(.tape), colour: machine.lights.contains(.recording) ? .red : .green) }.help("The tape deck") }
                ForEach(0..<2) { d in
                    let on = machine.lights.contains(d == 0 ? .driveA : .driveB)
                    if on || machine.drives[d] != nil || machine.model.family == .ql || machine.model.id == "plus3" && d == 0 {
                        Button { Windows.open(.drives) } label: { Light(label: machine.model.id == "plus3" ? "DISC \(d == 0 ? "A" : "B")" : machine.model.family == .ql ? "MDV\(d + 1)" : "DRIVE \(d + 1)", on: on, colour: machine.lights.contains(.writing) ? .orange : .red) }.help("What’s in \(machine.driveName(d).lowercased())")
                    }
                }
                if machine.network != nil || machine.lights.contains(.network) { Light(label: "NET", on: machine.lights.contains(.network), colour: .cyan) }
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 8)
        }
    }
}

struct Light: View {
    let label: String, on: Bool, colour: Color
    var body: some View {
        VStack(spacing: 2) {
            Circle().fill(on ? colour : Color.secondary.opacity(0.25)).shadow(color: on ? colour.opacity(0.8) : .clear, radius: 3).frame(width: 7, height: 7)
            Text(label).font(.system(size: 8, weight: .medium)).foregroundStyle(.secondary)
        }
        .accessibilityElement()
        .accessibilityLabel("\(label) light \(on ? "on" : "off")")
    }
}

struct MediaItems: View {
    let machine: Machine
    var body: some View {
        Button("Open…") { Machine.openFile() }
        Divider()
        Button("Put In a Tape…") { machine.insertTape() }.disabled(!machine.isOn)
        ForEach(machine.otherSides(machine.tape), id: \.self) { u in
            Toggle(u.deletingPathExtension().lastPathComponent, isOn: Binding(get: { u == machine.tape?.url }, set: { _ in machine.insert(u) }))
        }
        Button("Eject Tape") { machine.deck("eject") }.disabled(machine.tape == nil)
        Divider()
        ForEach(0..<2) { d in
            Menu(machine.driveName(d)) {
                Button("Put Something In…") { machine.insertDrive(d) }
                Button("New Blank…") { machine.newDisc(d) }
                ForEach(machine.otherSides(machine.drives[d]), id: \.self) { u in
                    Toggle(u.deletingPathExtension().lastPathComponent, isOn: Binding(get: { u == machine.drives[d]?.url }, set: { _ in machine.insert(u, drive: d) }))
                }
                Button("Eject") { machine.eject(d) }.disabled(machine.drives[d] == nil)
            }.disabled(!machine.isOn)
        }
        Divider()
        RecentItems()
    }
}

struct RecentItems: View {
    var body: some View {
        ForEach(AppSettings.shared.recent.prefix(10), id: \.self) { p in
            Button(GameLibrary.tidy(((p as NSString).lastPathComponent as NSString).deletingPathExtension)) { Fleet.shared.current.open(URL(fileURLWithPath: p)) }
        }
    }
}

struct StateItems: View {
    let machine: Machine
    var body: some View {
        let _ = machine.mediaNumber
        Button("Quick Save") { machine.quickSave() }
        Section("The Last Five") {
            ForEach(machine.quickSaves) { q in
                Button { machine.quickLoad(q) } label: {
                    if let i = q.image { Image(nsImage: Self.small(i)) }
                    Text(q.date.formatted(date: .abbreviated, time: .standard))
                }
            }
        }
        Divider()
        Button("Save State As…") { machine.saveStateAs() }
        Button("Save Snapshot for Other Emulators…") { machine.saveStateAs(snapshot: true) }.disabled(machine.model.family == .ql)
        Button("Load State…") { machine.loadStateFrom() }
    }
    private static func small(_ i: NSImage) -> NSImage {
        let r = i.copy() as! NSImage
        r.size = NSSize(width: 48, height: 48 * i.size.height / max(1, i.size.width))
        return r
    }
}

struct DisplayItems: View {
    @State private var settings = AppSettings.shared
    var body: some View {
        Picker("Display", selection: $settings.displayStyle) { ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) } }.pickerStyle(.inline)
        Picker("Monitor", selection: $settings.monitor) { ForEach(Monitor.allCases) { Text($0.name).tag($0) } }
    }
}

/// The last minute, as pictures to go back to.
struct RewindSheet: View {
    let machine: Machine
    @Environment(\.dismiss) private var dismiss
    @State private var shots: [(at: UInt64, image: CGImage)] = []
    @State private var now: UInt64 = 0
    @State private var hz = 1.0
    @State private var chosen = 0.0
    @State private var wasPaused = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Rewind").font(.title2.bold())
            if shots.isEmpty {
                ContentUnavailableView("Nothing to go back to yet", systemImage: "backward.fill", description: Text("Play for a moment first."))
            } else {
                let i = min(Int(chosen), shots.count - 1)
                Image(decorative: shots[i].image, scale: 1).resizable().interpolation(.medium).aspectRatio(4 / 3, contentMode: .fit)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                HStack(spacing: 2) {
                    ForEach(Array(stride(from: 0, to: shots.count, by: max(1, shots.count / 12))), id: \.self) { n in
                        Image(decorative: shots[n].image, scale: 1).resizable().aspectRatio(4 / 3, contentMode: .fit)
                            .overlay { if abs(n - i) < max(1, shots.count / 12) / 2 + 1 { Rectangle().strokeBorder(.tint, lineWidth: 2) } }
                            .onTapGesture { chosen = Double(n) }
                    }
                }
                Slider(value: $chosen, in: 0...Double(max(1, shots.count - 1)), step: 1) { Text("When") }.labelsHidden()
                Text("\((Double(now - shots[i].at) / hz).formatted(.number.precision(.fractionLength(1)))) seconds ago").foregroundStyle(.secondary).monospacedDigit()
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { if !wasPaused { machine.resume() }; dismiss() }.keyboardShortcut(.cancelAction)
                Button("Go Back Here") {
                    let at = shots[min(Int(chosen), shots.count - 1)].at
                    machine.host?.send { _ = try? $0.command("go_to", ["at": at]) }
                    machine.resume()
                    dismiss()
                }.keyboardShortcut(.defaultAction).disabled(shots.isEmpty)
            }
        }
        .padding(22)
        .frame(width: 620)
        .task {
            wasPaused = machine.paused
            hz = machine.host?.published.hz ?? 1
            machine.pause()
            let size = Sinclair.thumbnailSize
            guard let r = try? await machine.host?.answer({ s -> (UInt64, [(UInt64, [UInt32])]) in
                let n = (s.object("timeline")["snapshots"] as? [Any])?.count ?? 0
                return (s.now, (0..<n).map { let t = s.thumbnail($0); return (t.at, t.pixels) })
            }) else { return }
            now = r.0
            shots = r.1.compactMap { s in CGImage.pixels(s.1, width: size.width, height: size.height).map { (s.0, $0) } }
            chosen = Double(max(0, shots.count - 1))
        }
    }
}
