import SinclairKit
import CGtk
import Foundation

@MainActor
enum SettingsWindow {
    private static var s: AppSettings { .shared }
    private(set) static var open: Dialog?
    private(set) static var pages: ViewStack?
    private static func changed() { for m in Fleet.shared.machines { m.optionsChanged() } }

    static func show() {
        if open != nil { return }
        let p = ViewStack().add(general(), name: "general", title: "General", icon: "preferences-system-symbolic").add(picture(), name: "picture", title: "Picture & Sound", icon: "video-display-symbolic")
            .add(keyboard(), name: "keyboard", title: "Keyboard", icon: "input-keyboard-symbolic").add(controllers(), name: "controllers", title: "Controllers", icon: "input-gaming-symbolic")
        let tabs = p.switcher()
        // (Names under the pictures: beside them, there isn't room for them all in a small window's.)
        adw_view_switcher_set_policy(OpaquePointer(tabs.widget), ADW_VIEW_SWITCHER_POLICY_NARROW)
        let d = Dialog(title: "Preferences", content: ToolbarView(content: p).top(HeaderBar(title: tabs)), width: 740, height: 660)
        (open, pages) = (d, p)
        d.onClosed { open = nil }
        d.present(over: Ask.parent)
    }

    /// A switch for a setting, that follows it wherever it's changed.
    static func toggle(_ title: String, _ about: String? = nil, _ path: ReferenceWritableKeyPath<AppSettings, Bool>, _ then: @escaping () -> Void = {}) -> SwitchRow {
        let r = SwitchRow(title, subtitle: about, isOn: s[keyPath: path]) { if s[keyPath: path] != $0 { s[keyPath: path] = $0; then() } }
        r.track { r.isOn = s[keyPath: path] }
        return r
    }
    static func pick<T: Equatable>(_ title: String, _ about: String? = nil, _ all: [(T, String)], _ path: ReferenceWritableKeyPath<AppSettings, T>, _ then: @escaping () -> Void = {}) -> ComboRow {
        let r = choice(title, about, all, s[keyPath: path]) { if s[keyPath: path] != $0 { s[keyPath: path] = $0; then() } }
        r.track { r.selected = all.firstIndex { $0.0 == s[keyPath: path] } ?? 0 }
        return r
    }
    static func choice<T: Equatable>(_ title: String, _ about: String? = nil, _ all: [(T, String)], _ now: T, _ set: @escaping (T) -> Void) -> ComboRow {
        let r = ComboRow(title, subtitle: about, items: all.map(\.1), selected: all.firstIndex { $0.0 == now } ?? 0) { set(all[$0].0) }
        linux_preferences_combo_row_full_labels(cast(r.widget))
        return r
    }

    private static func general() -> Widget {
        PreferencesPage {
            PreferencesGroup {
                choice("When \(App.name) opens, show", nil, LaunchScreen.allCases.map { ($0, $0.title) }, LaunchScreen.preference) { AppSettings.store.set($0.rawValue, forKey: LaunchScreen.key) }
                Updates.row()
                pick("A new window is a", nil, Model.all.map { ($0.id, $0.name) }, \.model)
            }
            PreferencesGroup(title: "Loading") {
                toggle("Load tapes at full speed", "In seconds. Turn it off for the five minutes of stripes, as it was.", \.fastTape, changed)
                toggle("Fast discs and Microdrives", "The drive doesn’t wait for things to come round. A few protected discs mind.", \.fastDisc, changed)
            }
            PreferencesGroup(title: "Running") {
                toggle("Rewind", "Keeps the last minute, to go back to and for the debugger’s backwards steps.", \.rewindEnabled, changed)
                toggle("Pause when \(App.name)’s in the background", nil, \.pauseInBackground)
            }
            PreferencesGroup(title: "AI Agents") {
                toggle("Let agents attach", "Programs on this computer, run by you, can work the machine in front with MCP. Changes when \(App.name) next opens.", \.servesAgents)
            }
            PreferencesGroup {
                ActionRow("Original discs", subtitle: "What’s saved to a disc or cartridge goes into its file. A copy’s kept here of how each was at first.")
                    .suffix(Button("Show in Files") { Platform.reveal(AppSettings.folder("Original Discs")) }.align(vertical: GTK_ALIGN_CENTER))
            }
        }
    }

    private static func picture() -> Widget {
        let heard = { for m in Fleet.shared.machines { m.applyVolume() } }
        let volume = Scale(value: s.volume, range: 0...1, step: 0.05) { s.volume = $0; heard() }.drawValue(false).size(width: 240).accessibleLabel("Volume")
        return PreferencesPage {
            PreferencesGroup(title: "Picture") {
                pick("Style", nil, DisplayStyle.allCases.map { ($0, $0.name) }, \.displayStyle)
                pick("Monitor", "Colours become shades by their brightness on the others.", Monitor.allCases.map { ($0, $0.name) }, \.monitor)
            }
            PreferencesGroup(title: "Sound") {
                ActionRow("Volume").suffix(volume)
                toggle("Mute", nil, \.muted, heard)
                toggle("Stereo", "The 128’s three channels spread out, as people wired them. Otherwise they’re in the middle.", \.stereo, changed)
                toggle("Hear tapes load", nil, \.tapeSound, changed)
            }
        }
    }

    private static func keyboard() -> Widget {
        let mode = pick("Keys go by", nil, KeyboardMode.allCases.map { ($0, $0.name) }, \.keyboardMode) { InputCenter.shared.releaseKeys() }
        // (Under the row, not in it, where it leaves no room for the choice.)
        let how = Label("", style: "caption", "dim-label").wrap().xalign(0).margin(top: 8, start: 12, end: 12)
        how.track { how.text = s.keyboardMode == .characters ? "Type as you always do: every symbol comes out as it’s marked on your keyboard." : "Best for games with keys side by side." }
        var family = Fleet.shared.front.model.family
        let families: [(Family, String)] = [(.spectrum, "Spectrum"), (.zx81, "ZX80 and ZX81"), (.ql, "QL")]
        let map = KeyMapEditor(title: "Keys of Your Own", about: "A game in the library can have its own as well: see its Details.", { s.keyMaps[family.rawValue] ?? [:] }, { s.keyMaps[family.rawValue] = $0 }, { family })
        map.group.headerSuffix(ToggleGroup(families.map(\.1), selected: families.firstIndex { $0.0 == family } ?? 0) { family = families[$0].0; map.fill() }.accessibleLabel("For").align(vertical: GTK_ALIGN_CENTER))
        return PreferencesPage {
            PreferencesGroup(description: "Shift is CAPS SHIFT, and Ctrl or AltGr is SYMBOL SHIFT (or the QL’s CTRL and ALT). Tab is EXTENDED MODE, Esc is BREAK, and Backspace and the arrows work. The left Alt key is for \(App.name)’s own shortcuts.") { mode; how }
            PreferencesGroup(title: "Joystick on the Keyboard") {
                toggle("These keys are the joystick", "The joystick button at the top of the window does this too. Which joystick it is, is in Machine ▸ Hardware.", \.keyboardJoystick) { InputCenter.shared.releaseKeys() }
                for k in JoystickKey.allCases {
                    ActionRow(k.name).suffix(KeyCatcher({ MacKey.name(s.joystickKeys[k.rawValue] ?? 0) }) { s.joystickKeys[k.rawValue] = $0 })
                }
            }.headerSuffix(Button("Restore Defaults") { s.joystickKeys = JoystickKey.standard }.style("flat"))
            map.group
            PreferencesGroup {
                pick("The computer’s mouse", "As a Kempston mouse, if Machine ▸ Hardware has one plugged in. Captured, Ctrl and Alt together let it go. Following, the program’s own pointer moves with yours.", MouseMode.allCases.map { ($0, $0.name) }, \.mouseMode)
            }
        }
    }

    private static func controllers() -> Widget {
        let connected = ActionRow("Connected")
        connected.track { let n = InputCenter.shared.names; connected.subtitle = n.isEmpty ? "None" : n.joined(separator: ", ") }
        return PreferencesPage {
            PreferencesGroup(description: "Any controller that works with your computer works here. The first is the first joystick, set up below; a second is the second. Machine ▸ Hardware chooses between Kempston, Sinclair and cursor joysticks.") {
                connected
                pick("The stick and D-pad are", nil, PadDirections.allCases.map { ($0, $0.name) }, \.padDirections)
            }
            PreferencesGroup(title: "Buttons") {
                for b in PadButton.allCases { KeyPicker.row(b.name, .spectrum, s.padButtons[b.rawValue] ?? "", following: { s.padButtons[b.rawValue] ?? "" }) { if s.padButtons[b.rawValue] != $0 { s.padButtons[b.rawValue] = $0 } } }
            }.headerSuffix(Button("Restore Defaults") { s.padButtons = PadButton.standard; s.padDirections = .joystick }.style("flat"))
        }
    }
}

/// A button that takes the next key pressed.
@MainActor
final class KeyCatcher: Widget {
    private var waiting = false
    init(_ title: @escaping @MainActor () -> String, _ take: @escaping @MainActor (UInt16) -> Void) {
        let b = Button()
        super.init(b.widget)
        align(vertical: GTK_ALIGN_CENTER)
        b.size(width: 130)
        b.keep(self)
        let label = { [unowned self] in b.label = waiting ? "Press a key…" : title(); b.setStyle("accent", waiting) }
        b.track { label() }
        b.onClicked { [unowned self] in waiting = true; b.grabFocus(); label() }
        let keys = KeyController()
        keys.phase(GTK_PHASE_CAPTURE)
        keys.onPressed { [unowned self] _, code, _ in
            guard waiting, let k = PCKeys.macCode(code) else { return false }
            // (Shifts are the machine's own, and aren't to be had.)
            if [kVK_Shift, kVK_RightShift, kVK_Control, kVK_RightControl, kVK_Option, kVK_RightOption, kVK_Command, kVK_RightCommand, kVK_CapsLock].contains(Int(k)) { return true }
            waiting = false
            // (Escape gives up.)
            if Int(k) != kVK_Escape { take(k) }
            label()
            return true
        }
        b.add(keys)
        let focus = FocusController()
        focus.onLeave { [unowned self] in waiting = false; label() }
        b.add(focus)
    }
}

/// Which Sinclair key.
@MainActor
enum KeyPicker {
    static func label(_ n: String) -> String {
        if n.hasPrefix("joy ") { return "Joystick: " + n.dropFirst(4) }
        if n.hasPrefix("joy2 ") { return "Second joystick: " + n.dropFirst(5) }
        return n.uppercased()
    }
    /// With `following`, it keeps up with a setting that something else can change.
    static func row(_ title: String, _ family: Family, _ now: String, following: (() -> String)? = nil, _ set: @escaping (String) -> Void) -> ComboRow {
        let names = [""] + Keys.named(family).map(\.name)
        let r = ComboRow(title, items: names.map { $0.isEmpty ? "Nothing" : label($0) }, selected: names.firstIndex(of: now) ?? 0) { set(names[$0]) }
        if let following { r.track { r.selected = names.firstIndex(of: following()) ?? 0 } }
        return r
    }
}

/// Which Sinclair key each of the computer's is.
@MainActor
final class KeyMapEditor {
    let group: PreferencesGroup
    private var rows: [Widget] = []
    private let keys: () -> [String: String], set: ([String: String]) -> Void, family: () -> Family
    init(title: String, about: String? = nil, _ keys: @escaping () -> [String: String], _ set: @escaping ([String: String]) -> Void, _ family: @escaping () -> Family) {
        (group, self.keys, self.set, self.family) = (PreferencesGroup(title: title, description: about) {}, keys, set, family)
        group.keep(self)
        fill()
    }
    func fill() {
        rows.forEach(group.remove)
        rows = keys().sorted { (Int($0.key) ?? 0) < (Int($1.key) ?? 0) }.map { code, key in
            let r = KeyPicker.row("\(MacKey.name(UInt16(code) ?? 0))  →", family(), key) { [unowned self] in var k = keys(); k[code] = $0; set(k) }
            adw_action_row_add_suffix(cast(r.widget), Button(icon: "list-remove-symbolic") { [unowned self] in
                var k = keys(); k[code] = nil; set(k)
                MainLoop.after(0) { [weak self] in self?.fill() }
            }.style("flat", "circular").align(vertical: GTK_ALIGN_CENTER).accessibleLabel("Take away").widget)
            return r
        }
        rows.append(ActionRow("Another").suffix(KeyCatcher({ "Add a Key…" }) { [unowned self] c in
            var k = keys(); k["\(c)"] = "space"; set(k)
            MainLoop.after(0) { [weak self] in self?.fill() }
        }))
        rows.forEach(group.add)
    }
}

/// A game's own controls.
@MainActor
enum ControlsEditor {
    static func make(_ now: GameControls, _ family: Family, _ changed: @escaping (GameControls) -> Void) -> [Widget] {
        var c = now { didSet { changed(c) } }
        let buttons = PadButton.allCases.map { b in KeyPicker.row(b.name, family, (c.padButtons ?? AppSettings.shared.padButtons)[b.rawValue] ?? "") { c.padButtons?[b.rawValue] = $0 } }
        for b in buttons { b.isVisible = c.padButtons != nil }
        let map = KeyMapEditor(title: "Keys", { c.keys }, { c.keys = $0 }, { family })
        return [
            PreferencesGroup(title: "Controls for This Game") {
                SettingsWindow.choice("Joystick on the keyboard", nil, [(Bool?.none, "As in Preferences"), (true, "On"), (false, "Off")], c.keyboardJoystick) { c.keyboardJoystick = $0 }
                SettingsWindow.choice("A controller’s stick is", nil, [(PadDirections?.none, "As in Preferences")] + PadDirections.allCases.map { ($0, $0.name) }, c.padDirections) { c.padDirections = $0 }
                SwitchRow("A controller’s buttons are different", isOn: c.padButtons != nil) { on in
                    c.padButtons = on ? AppSettings.shared.padButtons : nil
                    for b in buttons { b.isVisible = on }
                }
                buttons
            },
            map.group,
        ]
    }
}
