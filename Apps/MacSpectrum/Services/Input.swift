import AppKit
import Carbon.HIToolbox
import GameController
import SinclairKit

/// How the Mac's keys become a Sinclair's.
enum KeyboardMode: String, CaseIterable, Identifiable {
    /// What's typed is what the Mac's keys say, whichever keys the computer needed for it.
    case characters
    /// Each key's the one in the same place.
    case positions
    var id: Self { self }
    var name: String { self == .characters ? "What the Mac’s keys say" : "Where they are" }
}

/// The joystick on the keyboard.
enum JoystickKey: String, CaseIterable, Identifiable {
    case up, down, left, right, fire
    var id: Self { self }
    var name: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }
    var key: String { "joy \(rawValue)" }
    static let standard: [String: UInt16] = [
        "up": UInt16(kVK_UpArrow), "down": UInt16(kVK_DownArrow), "left": UInt16(kVK_LeftArrow), "right": UInt16(kVK_RightArrow), "fire": UInt16(kVK_Space),
    ]
}

/// What a game controller's stick and D-pad do.
enum PadDirections: String, CaseIterable, Identifiable, Codable {
    case joystick, cursors, qaop
    var id: Self { self }
    var name: String {
        switch self {
        case .joystick: "The joystick"
        case .cursors: "The cursor keys"
        case .qaop: "Q, A, O and P"
        }
    }
    /// Up, down, left and right.
    var keys: [String] {
        switch self {
        case .joystick: ["joy up", "joy down", "joy left", "joy right"]
        case .cursors: ["up", "down", "left", "right"]
        case .qaop: ["q", "a", "o", "p"]
        }
    }
}

enum PadButton: String, CaseIterable, Identifiable {
    case a, b, x, y, leftShoulder, rightShoulder, leftTrigger, rightTrigger, menu, options
    var id: Self { self }
    var name: String {
        switch self {
        case .a: "A, or Cross"
        case .b: "B, or Circle"
        case .x: "X, or Square"
        case .y: "Y, or Triangle"
        case .leftShoulder: "Left shoulder"
        case .rightShoulder: "Right shoulder"
        case .leftTrigger: "Left trigger"
        case .rightTrigger: "Right trigger"
        case .menu: "Menu"
        case .options: "Options"
        }
    }
    static let standard = ["a": "joy fire", "b": "joy fire 2", "x": "space", "y": "enter", "rightTrigger": "joy fire", "leftShoulder": "1", "rightShoulder": "2", "menu": "enter", "options": "space"]
    func isPressed(_ g: GCExtendedGamepad) -> Bool {
        switch self {
        case .a: g.buttonA.isPressed
        case .b: g.buttonB.isPressed
        case .x: g.buttonX.isPressed
        case .y: g.buttonY.isPressed
        case .leftShoulder: g.leftShoulder.isPressed
        case .rightShoulder: g.rightShoulder.isPressed
        case .leftTrigger: g.leftTrigger.isPressed
        case .rightTrigger: g.rightTrigger.isPressed
        case .menu: g.buttonMenu.isPressed
        case .options: g.buttonOptions?.isPressed == true
        }
    }
}

/// A game's own controls, over the usual ones.
struct GameControls: Codable, Equatable {
    /// The Mac's key code to a Sinclair key's name.
    var keys: [String: String] = [:]
    var keyboardJoystick: Bool?
    var padDirections: PadDirections?
    var padButtons: [String: String]?
    var isEmpty: Bool { self == GameControls() }
}

enum MacKey {
    /// Keys that are the same in both modes.
    private static let always: [Int: String] = [
        kVK_UpArrow: "up", kVK_DownArrow: "down", kVK_LeftArrow: "left", kVK_RightArrow: "right", kVK_Return: "enter", kVK_ANSI_KeypadEnter: "enter", kVK_Delete: "delete",
        kVK_Escape: "break", kVK_Tab: "extend mode", kVK_Space: "space",
        kVK_F1: "edit", kVK_F2: "caps lock", kVK_F3: "true video", kVK_F4: "inverse video", kVK_F9: "graphics",
        kVK_ANSI_Keypad0: "0", kVK_ANSI_Keypad1: "1", kVK_ANSI_Keypad2: "2", kVK_ANSI_Keypad3: "3", kVK_ANSI_Keypad4: "4", kVK_ANSI_Keypad5: "5",
        kVK_ANSI_Keypad6: "6", kVK_ANSI_Keypad7: "7", kVK_ANSI_Keypad8: "8", kVK_ANSI_Keypad9: "9",
    ]
    private static let ql: [Int: String] = [
        kVK_Escape: "esc", kVK_Tab: "tab", kVK_F1: "f1", kVK_F2: "f2", kVK_F3: "f3", kVK_F4: "f4", kVK_F5: "f5",
    ]
    private static let placed: [Int: String] = [
        kVK_ANSI_1: "1", kVK_ANSI_2: "2", kVK_ANSI_3: "3", kVK_ANSI_4: "4", kVK_ANSI_5: "5", kVK_ANSI_6: "6", kVK_ANSI_7: "7", kVK_ANSI_8: "8", kVK_ANSI_9: "9", kVK_ANSI_0: "0",
        kVK_ANSI_Minus: "-", kVK_ANSI_Equal: "=", kVK_ANSI_Q: "q", kVK_ANSI_W: "w", kVK_ANSI_E: "e", kVK_ANSI_R: "r", kVK_ANSI_T: "t", kVK_ANSI_Y: "y", kVK_ANSI_U: "u",
        kVK_ANSI_I: "i", kVK_ANSI_O: "o", kVK_ANSI_P: "p", kVK_ANSI_LeftBracket: "[", kVK_ANSI_RightBracket: "]", kVK_ANSI_A: "a", kVK_ANSI_S: "s", kVK_ANSI_D: "d",
        kVK_ANSI_F: "f", kVK_ANSI_G: "g", kVK_ANSI_H: "h", kVK_ANSI_J: "j", kVK_ANSI_K: "k", kVK_ANSI_L: "l", kVK_ANSI_Semicolon: ";", kVK_ANSI_Quote: "'",
        kVK_ANSI_Backslash: "\\", kVK_ANSI_Z: "z", kVK_ANSI_X: "x", kVK_ANSI_C: "c", kVK_ANSI_V: "v", kVK_ANSI_B: "b", kVK_ANSI_N: "n", kVK_ANSI_M: "m",
        kVK_ANSI_Comma: ",", kVK_ANSI_Period: ".", kVK_ANSI_Slash: "/", kVK_ANSI_Grave: "£", kVK_ISO_Section: "£",
    ]
    static let same = table(always, always.merging(ql) { $1 }), positions = table(placed, placed)
    private static func table(_ m: [Int: String], _ q: [Int: String]) -> [Family: [UInt16: [UInt8]]] {
        Dictionary(uniqueKeysWithValues: [Family.spectrum, .zx81, .ql].map { f in
            (f, Dictionary(uniqueKeysWithValues: (f == .ql ? q : m).compactMap { k, n in codes(n, f).map { (UInt16(k), $0) } }))
        })
    }
    /// A key by name; one that a family hasn't got is the nearest thing it has.
    static func codes(_ n: String, _ f: Family) -> [UInt8]? {
        if let c = Keys.codes(n, f) { return c }
        if f == .zx81 { return ["joy up": "7", "joy down": "6", "joy left": "5", "joy right": "8", "joy fire": "0", "break": "space"][n].flatMap { Keys.codes($0, f) } }
        return nil
    }
    /// The ZX80's symbols aren't where the ZX81's are.
    private static let zx80: [Character: String] = [
        "\"": "y", "$": "u", "(": "i", ")": "o", "*": "p", "-": "j", "+": "k", "=": "l", ":": "z", ";": "x", "?": "c", "/": "v", "<": "n", ">": "m", ",": ".", "£": "space",
    ]
    static func stroke(_ c: Character, _ m: Model) -> [UInt8]? {
        if m.id == "zx80", let k = zx80[c] { return (Keys.codes("shift", .zx81) ?? []) + (Keys.codes(k, .zx81) ?? []) }
        return Keys.stroke(c, m.family)
    }

    static func name(_ code: UInt16) -> String {
        let named: [Int: String] = [
            kVK_UpArrow: "↑", kVK_DownArrow: "↓", kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_Return: "Return", kVK_Space: "Space", kVK_Tab: "Tab",
            kVK_Delete: "Delete", kVK_Escape: "Esc", kVK_Shift: "Shift", kVK_RightShift: "Right Shift", kVK_Control: "Control", kVK_Option: "Option",
            kVK_RightOption: "Right Option", kVK_ANSI_KeypadEnter: "Enter",
        ]
        if let n = named[Int(code)] { return n }
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let p = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return "Key \(code)" }
        let data = Unmanaged<CFData>.fromOpaque(p).takeUnretainedValue() as Data
        var dead: UInt32 = 0, n = 0, chars = [UniChar](repeating: 0, count: 4)
        data.withUnsafeBytes {
            _ = UCKeyTranslate($0.bindMemory(to: UCKeyboardLayout.self).baseAddress!, code, UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
                               OptionBits(kUCKeyTranslateNoDeadKeysBit), &dead, 4, &n, &chars)
        }
        let s = String(utf16CodeUnits: chars, count: n).uppercased()
        return s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Key \(code)" : s
    }
}

/// The keyboard, the pointer and the Mac's game controllers, for whichever
/// machine's in front.
@MainActor
final class InputCenter {
    static let shared = InputCenter()
    private struct Held { var codes: [UInt8]; /// It has all the shifts it needs, whatever the user's holding.
        var whole = false }
    private var held: [UInt16: Held] = [:]
    private var order: [UInt16] = []
    private var modifiers: NSEvent.ModifierFlags = []
    private var capsTap = false
    /// Held on the picture of the keyboard.
    private var drawn: [UInt8] = []
    private var buttons: UInt8 = 0
    private(set) var controllers: [GCController] = []
    /// What's down, for the tests.
    private(set) var pressed = Keys()
    private var machine: Machine { Fleet.shared.front }
    private weak var last: EmulatorHost?

    private init() {
        for n in [Notification.Name.GCControllerDidConnect, .GCControllerDidDisconnect] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { _ in MainActor.assumeIsolated { InputCenter.shared.refresh() } }
        }
        refresh()
    }

    private func refresh() {
        controllers = GCController.controllers().filter { $0.extendedGamepad != nil }
        for c in controllers {
            c.extendedGamepad?.valueChangedHandler = { _, _ in MainActor.assumeIsolated { InputCenter.shared.update() } }
        }
        update()
    }

    /// What a key would press.
    private func translate(_ code: UInt16, _ characters: String?, _ plain: String?, _ m: NSEvent.ModifierFlags) -> Held? {
        let s = AppSettings.shared, model = machine.model, f = model.family, game = machine.controls
        if let n = game?.keys["\(code)"] ?? s.keyMaps[f.rawValue]?["\(code)"], let c = MacKey.codes(n, f) { return Held(codes: c) }
        if game?.keyboardJoystick ?? s.keyboardJoystick, let j = JoystickKey.allCases.first(where: { s.joystickKeys[$0.rawValue] == code }), let c = MacKey.codes(j.key, f) { return Held(codes: c) }
        if let c = MacKey.same[f]?[code] { return Held(codes: c) }
        let place = MacKey.positions[f]?[code].map { Held(codes: $0) }
        if s.keyboardMode == .positions { return place }
        // With SYMBOL SHIFT, it's the key that matters, not what it types.
        if !m.isDisjoint(with: [.control, .option]) { return plain?.lowercased().first.flatMap { MacKey.stroke($0, model) }.map { Held(codes: $0) } ?? place }
        guard let c = characters?.first ?? plain?.first, let k = MacKey.stroke(c, model) else { return place }
        return Held(codes: k, whole: true)
    }

    @discardableResult
    func keyDown(_ code: UInt16, characters: String?, plain: String?, modifiers m: NSEvent.ModifierFlags = []) -> Bool {
        if held[code] != nil { return true }
        guard let h = translate(code, characters, plain, m) else { return false }
        held[code] = h
        order.append(code)
        update()
        return true
    }
    func keyUp(_ code: UInt16) {
        held[code] = nil
        order.removeAll { $0 == code }
        update()
    }
    func flags(_ code: UInt16, _ m: NSEvent.ModifierFlags) {
        let was = modifiers
        modifiers = m
        // (The Mac's own CAPS LOCK does the work when characters are what matter.)
        if Int(code) == kVK_CapsLock, AppSettings.shared.keyboardMode == .positions, was.contains(.capsLock) != m.contains(.capsLock) {
            capsTap = true
            Task { try? await Task.sleep(for: .milliseconds(100)); capsTap = false; update() }
        }
        update()
    }
    func releaseKeys() { held.removeAll(); order.removeAll(); modifiers = []; buttons = 0; update() }
    /// The picture of the keyboard's keys.
    func hold(_ codes: [UInt8]) { drawn = codes; update() }
    func button(_ n: Int, _ down: Bool) { if down { buttons |= 1 << n } else { buttons &= ~(1 << n) }; update() }

    func update() {
        let f = machine.model.family
        var k = Keys()
        let press = { (n: String) in for c in MacKey.codes(n, f) ?? [] { k.press(c) } }
        for h in held.values { for c in h.codes { k.press(c) } }
        // The last key typed has the say about the shifts.
        if held[order.last ?? .max]?.whole != true {
            if modifiers.contains(.shift) { press(f == .spectrum ? "caps shift" : "shift") }
            if modifiers.contains(.control) { press(f == .spectrum ? "symbol shift" : "control") }
            if modifiers.contains(.option) { press(f == .spectrum ? "symbol shift" : "alt") }
        }
        if capsTap { press("caps lock") }
        for c in drawn { k.press(c) }
        k.buttons = buttons
        for (i, c) in controllers.prefix(2).enumerated() { if let g = c.extendedGamepad { read(g, player: i, f, &k) } }
        pressed = k
        let h = machine.host
        // (What was in front lets go of everything.)
        if let last, last !== h { last.setInput(Keys()) }
        last = h
        h?.setInput(k)
    }

    private func read(_ g: GCExtendedGamepad, player: Int, _ f: Family, _ k: inout Keys) {
        let s = AppSettings.shared, game = machine.controls, stick = g.leftThumbstick
        let ways = player == 0 ? (game?.padDirections ?? s.padDirections).keys : ["joy2 up", "joy2 down", "joy2 left", "joy2 right"]
        let on = [g.dpad.up.isPressed || stick.yAxis.value > 0.5, g.dpad.down.isPressed || stick.yAxis.value < -0.5,
                  g.dpad.left.isPressed || stick.xAxis.value < -0.5, g.dpad.right.isPressed || stick.xAxis.value > 0.5]
        let press = { (n: String, k: inout Keys) in for c in MacKey.codes(n, f) ?? [] { k.press(c) } }
        for (o, w) in zip(on, ways) where o { press(w, &k) }
        if player == 1 {
            if g.buttonA.isPressed { press("joy2 fire", &k) }
            if g.buttonB.isPressed { press("joy2 fire 2", &k) }
            return
        }
        let map = game?.padButtons ?? s.padButtons
        for b in PadButton.allCases where b.isPressed(g) { if let n = map[b.rawValue] { press(n, &k) } }
    }
}
