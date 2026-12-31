import AppKit
import Carbon.HIToolbox
import GameController
import SinclairKit

extension PadButton {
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

extension MacKey {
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
