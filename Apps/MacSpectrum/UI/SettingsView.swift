import GameController
import SinclairKit
import SwiftUI

struct SettingsView: View {
    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { GeneralSettings() }
            Tab("Picture & Sound", systemImage: "tv") { PictureSettings() }
            Tab("Keyboard", systemImage: "keyboard") { KeyboardSettings() }
            Tab("Controllers", systemImage: "gamecontroller") { ControllerSettings() }
        }
        .frame(width: 600)
    }
}

@MainActor private func changed() { for m in Fleet.shared.machines { m.optionsChanged() } }

struct GeneralSettings: View {
    @State private var s = AppSettings.shared
    @AppStorage(LaunchScreen.key, store: AppSettings.store) private var launch = LaunchScreen.preference
    var body: some View {
        Form {
            Section {
                Picker("When MacSpectrum opens, show", selection: $launch) { ForEach(LaunchScreen.allCases) { Text($0.title).tag($0) } }
                Picker("A new window is a", selection: $s.model) { ForEach(Model.all) { Text($0.name).tag($0.id) } }
            }
            Section("Loading") {
                Toggle(isOn: $s.fastTape) { Text("Load tapes at full speed"); Text("In seconds. Turn it off for the five minutes of stripes, as it was.") }.onChange(of: s.fastTape) { changed() }
                Toggle(isOn: $s.fastDisc) { Text("Fast discs and Microdrives"); Text("The drive doesn’t wait for things to come round. A few protected discs mind.") }.onChange(of: s.fastDisc) { changed() }
            }
            Section("Running") {
                Toggle(isOn: $s.rewindEnabled) { Text("Rewind"); Text("Keeps the last minute, to go back to and for the debugger’s backwards steps.") }.onChange(of: s.rewindEnabled) { changed() }
                Toggle("Pause when MacSpectrum’s in the background", isOn: $s.pauseInBackground)
            }
            Section("AI Agents") {
                Toggle(isOn: $s.servesAgents) { Text("Let agents attach"); Text("Programs on this Mac, run by you, can work the machine in front with MCP. Changes when MacSpectrum next opens.") }
            }
            Section {
                LabeledContent { Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([AppSettings.folder("Original Discs")]) } } label: { Text("Original discs"); Text("What’s saved to a disc or cartridge goes into its file. A copy’s kept here of how each was at first.") }
            }
        }.formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
}

struct PictureSettings: View {
    @State private var s = AppSettings.shared
    var body: some View {
        Form {
            Section("Picture") {
                Picker("Style", selection: $s.displayStyle) { ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) } }.pickerStyle(.segmented)
                Picker(selection: $s.monitor) { ForEach(Monitor.allCases) { Text($0.name).tag($0) } } label: { Text("Monitor"); Text("Colours become shades by their brightness on the others.") }
            }
            Section("Sound") {
                Slider(value: $s.volume, in: 0...1) { Text("Volume") } minimumValueLabel: { Image(systemName: "speaker") } maximumValueLabel: { Image(systemName: "speaker.wave.3") }
                    .onChange(of: s.volume) { volume() }
                Toggle("Mute", isOn: $s.muted).onChange(of: s.muted) { volume() }
                Toggle(isOn: $s.stereo) { Text("Stereo"); Text("The 128’s three channels spread out, as people wired them. Otherwise they’re in the middle.") }.onChange(of: s.stereo) { changed() }
                Toggle("Hear tapes load", isOn: $s.tapeSound).onChange(of: s.tapeSound) { changed() }
            }
        }.formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
    private func volume() { for m in Fleet.shared.machines { m.applyVolume() } }
}

/// A button that takes the next key pressed.
struct KeyCatcher: View {
    let title: String
    let action: (UInt16) -> Void
    @State private var monitor: Any?
    var body: some View {
        Button(monitor == nil ? title : "Press a key…") {
            stop()
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { e in
                if e.type == .flagsChanged, e.modifierFlags.isDisjoint(with: [.shift, .control, .option]) { return e }
                // (Escape gives up. Shifts are the machine's own, and aren't to be had.)
                if e.type == .keyDown, e.keyCode != 53 { action(e.keyCode) }
                stop()
                return nil
            }
        }
        .foregroundStyle(monitor == nil ? Color.primary : .accentColor)
        .onDisappear { stop() }
    }
    private func stop() { if let monitor { NSEvent.removeMonitor(monitor) }; monitor = nil }
}

/// Which Sinclair key each of the Mac's is.
struct KeyMapEditor: View {
    @Binding var keys: [String: String]
    let family: Family
    var body: some View {
        ForEach(keys.keys.sorted { (Int($0) ?? 0) < (Int($1) ?? 0) }, id: \.self) { code in
            HStack {
                Text(MacKey.name(UInt16(code) ?? 0)).frame(width: 90, alignment: .leading)
                Image(systemName: "arrow.right").foregroundStyle(.secondary)
                KeyPicker(title: "Is", key: Binding(get: { keys[code] ?? "" }, set: { keys[code] = $0 }), family: family)
                Button { keys[code] = nil } label: { Image(systemName: "minus.circle") }.buttonStyle(.plain).foregroundStyle(.secondary).accessibilityLabel("Take away")
            }
        }
        KeyCatcher(title: "Add a Key…") { keys["\($0)"] = "space" }
    }
}

struct KeyPicker: View {
    let title: String
    @Binding var key: String
    let family: Family
    var body: some View {
        Picker(title, selection: $key) {
            Text("Nothing").tag("")
            ForEach(Keys.named(family)) { k in Text(Self.label(k.name)).tag(k.name) }
        }
    }
    static func label(_ n: String) -> String {
        if n.hasPrefix("joy ") { return "Joystick: " + n.dropFirst(4) }
        if n.hasPrefix("joy2 ") { return "Second joystick: " + n.dropFirst(5) }
        return n.uppercased()
    }
}

/// A game's own controls.
struct ControlsEditor: View {
    @Binding var controls: GameControls
    let family: Family
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker("Joystick on the keyboard", selection: $controls.keyboardJoystick) { Text("As in Settings").tag(Bool?.none); Text("On").tag(Bool?.some(true)); Text("Off").tag(Bool?.some(false)) }
            Picker("A controller’s stick is", selection: $controls.padDirections) { Text("As in Settings").tag(PadDirections?.none); ForEach(PadDirections.allCases) { Text($0.name).tag(PadDirections?.some($0)) } }
            Toggle("A controller’s buttons are different", isOn: Binding(get: { controls.padButtons != nil }, set: { controls.padButtons = $0 ? AppSettings.shared.padButtons : nil }))
            if controls.padButtons != nil {
                ForEach(PadButton.allCases) { b in KeyPicker(title: b.name, key: Binding(get: { controls.padButtons?[b.rawValue] ?? "" }, set: { controls.padButtons?[b.rawValue] = $0 }), family: family) }
            }
            Text("Keys").foregroundStyle(.secondary)
            KeyMapEditor(keys: $controls.keys, family: family)
        }.frame(maxWidth: 420, alignment: .leading)
    }
}

struct KeyboardSettings: View {
    @State private var s = AppSettings.shared
    @State private var family = Fleet.shared.front.model.family
    var body: some View {
        Form {
            Section {
                Picker(selection: $s.keyboardMode) { ForEach(KeyboardMode.allCases) { Text($0.name).tag($0) } } label: { Text("Keys go by"); Text(s.keyboardMode == .characters ? "Type as you always do: every symbol comes out as it’s marked on your Mac." : "Best for games with keys side by side.") }
                    .onChange(of: s.keyboardMode) { InputCenter.shared.releaseKeys() }
            } footer: { Text("Shift is CAPS SHIFT, and Control or Option is SYMBOL SHIFT (or the QL’s CTRL and ALT). Tab is EXTENDED MODE, Esc is BREAK, and Delete and the arrows work.").foregroundStyle(.secondary) }
            Section {
                Toggle(isOn: $s.keyboardJoystick) { Text("These keys are the joystick"); Text("The joystick button in the toolbar does this too. Which joystick it is, is in Machine ▸ Hardware.") }.onChange(of: s.keyboardJoystick) { InputCenter.shared.releaseKeys() }
                ForEach(JoystickKey.allCases) { k in LabeledContent(k.name) { KeyCatcher(title: MacKey.name(s.joystickKeys[k.rawValue] ?? 0)) { s.joystickKeys[k.rawValue] = $0 } } }
            } header: { HStack { Text("Joystick on the Keyboard"); Spacer(); Button("Restore Defaults") { s.joystickKeys = JoystickKey.standard } } }
            Section {
                Picker("For", selection: $family) { Text("Spectrum").tag(Family.spectrum); Text("ZX80 and ZX81").tag(Family.zx81); Text("QL").tag(Family.ql) }.pickerStyle(.segmented)
                KeyMapEditor(keys: Binding(get: { s.keyMaps[family.rawValue] ?? [:] }, set: { s.keyMaps[family.rawValue] = $0 }), family: family)
            } header: { Text("Keys of Your Own") } footer: { Text("A game in the library can have its own as well: see its Details.").foregroundStyle(.secondary) }
            Section {
                Picker(selection: $s.mouseMode) { ForEach(MouseMode.allCases) { Text($0.name).tag($0) } } label: { Text("The Mac’s mouse"); Text("As a Kempston mouse, if Machine ▸ Hardware has one plugged in. Captured, Control and Option together let it go. Following, the program’s own pointer moves with yours.") }
            }
        }
        .formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
}

struct ControllerSettings: View {
    @State private var s = AppSettings.shared
    @State private var connected: [String] = []
    var body: some View {
        Form {
            Section {
                LabeledContent("Connected", value: connected.isEmpty ? "None" : connected.joined(separator: ", "))
                Picker("The stick and D-pad are", selection: $s.padDirections) { ForEach(PadDirections.allCases) { Text($0.name).tag($0) } }
            } footer: { Text("Any controller that works with your Mac works here. The first is the first joystick, set up below; a second is the second. Machine ▸ Hardware chooses between Kempston, Sinclair and cursor joysticks.").foregroundStyle(.secondary) }
            Section {
                ForEach(PadButton.allCases) { b in KeyPicker(title: b.name, key: Binding(get: { s.padButtons[b.rawValue] ?? "" }, set: { s.padButtons[b.rawValue] = $0 }), family: .spectrum) }
            } header: { HStack { Text("Buttons"); Spacer(); Button("Restore Defaults") { s.padButtons = PadButton.standard; s.padDirections = .joystick } } }
        }
        .formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
        .onAppear { list() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidConnect)) { _ in list() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidDisconnect)) { _ in list() }
    }
    private func list() { connected = GCController.controllers().map { $0.vendorName ?? "Controller" } }
}
