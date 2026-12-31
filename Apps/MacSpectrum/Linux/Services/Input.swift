import SinclairKit
import CGtk
import CSDL3
import Foundation
import Observation

/// The keys that are held with others.
struct Modifiers: OptionSet, Sendable {
    let rawValue: Int
    /// `option`'s the right-hand Alt (AltGr): the left one's the app's own.
    static let shift = Modifiers(rawValue: 1), control = Modifiers(rawValue: 2), option = Modifiers(rawValue: 4), capsLock = Modifiers(rawValue: 8)
}

/// The keyboard, the pointer and the computer's game controllers (through
/// SDL), for whichever machine's in front.
@MainActor @Observable
final class InputCenter {
    static let shared = InputCenter()
    private struct Held { var codes: [UInt8]; /// It has all the shifts it needs, whatever the user's holding.
        var whole = false }
    @ObservationIgnored private var held: [UInt16: Held] = [:]
    @ObservationIgnored private var order: [UInt16] = []
    @ObservationIgnored private var modifiers: Modifiers = []
    @ObservationIgnored private var capsTap = false
    /// Held on the picture of the keyboard.
    @ObservationIgnored private var drawn: [UInt8] = []
    @ObservationIgnored private var buttons: UInt8 = 0
    @ObservationIgnored private var pads: [(id: SDL_JoystickID, pad: OpaquePointer)] = []
    /// What the controllers call themselves.
    private(set) var names: [String] = []
    /// What's down, for the tests.
    @ObservationIgnored private(set) var pressed = Keys()
    private var machine: Machine { Fleet.shared.front }
    @ObservationIgnored private weak var last: EmulatorHost?

    private init() {
        guard SDL.controllers else { return }
        // SDL's events, looked for often enough for a controller.
        g_timeout_add(8, { _ in MainActor.assumeIsolated { InputCenter.shared.look() }; return 1 }, nil)
    }

    private func look() {
        var e = SDL_Event(), changed = false
        while SDL_PollEvent(&e) {
            switch SDL_EventType(rawValue: e.type) {
            case SDL_EVENT_GAMEPAD_ADDED:
                if let p = SDL_OpenGamepad(e.gdevice.which) { pads.append((e.gdevice.which, p)) }
                refresh()
            case SDL_EVENT_GAMEPAD_REMOVED:
                if let i = pads.firstIndex(where: { $0.id == e.gdevice.which }) { SDL_CloseGamepad(pads.remove(at: i).pad) }
                refresh()
            case SDL_EVENT_GAMEPAD_AXIS_MOTION, SDL_EVENT_GAMEPAD_BUTTON_DOWN, SDL_EVENT_GAMEPAD_BUTTON_UP: changed = true
            default: break
            }
        }
        if changed { update() }
    }
    private func refresh() {
        names = pads.map { SDL_GetGamepadName($0.pad).map { String(cString: $0) } ?? "Controller" }
        update()
    }

    /// What a key would press.
    private func translate(_ code: UInt16, _ characters: String?, _ plain: String?, _ m: Modifiers) -> Held? {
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
    func keyDown(_ code: UInt16, characters: String?, plain: String?, modifiers m: Modifiers = []) -> Bool {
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
    func flags(_ code: UInt16, _ m: Modifiers) {
        let was = modifiers
        modifiers = m
        // (The computer's own Caps Lock does the work when characters are what matter.)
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
        for (i, c) in pads.prefix(2).enumerated() { read(c.pad, player: i, f, &k) }
        pressed = k
        let h = machine.host
        // (What was in front lets go of everything.)
        if let last, last !== h { last.setInput(Keys()) }
        last = h
        h?.setInput(k)
    }

    private func read(_ g: OpaquePointer, player: Int, _ f: Family, _ k: inout Keys) {
        let s = AppSettings.shared, game = machine.controls
        let ways = player == 0 ? (game?.padDirections ?? s.padDirections).keys : ["joy2 up", "joy2 down", "joy2 left", "joy2 right"]
        let x = axis(g, SDL_GAMEPAD_AXIS_LEFTX), y = axis(g, SDL_GAMEPAD_AXIS_LEFTY)
        let on = [SDL_GetGamepadButton(g, SDL_GAMEPAD_BUTTON_DPAD_UP) || y < -0.5, SDL_GetGamepadButton(g, SDL_GAMEPAD_BUTTON_DPAD_DOWN) || y > 0.5,
                  SDL_GetGamepadButton(g, SDL_GAMEPAD_BUTTON_DPAD_LEFT) || x < -0.5, SDL_GetGamepadButton(g, SDL_GAMEPAD_BUTTON_DPAD_RIGHT) || x > 0.5]
        let press = { (n: String, k: inout Keys) in for c in MacKey.codes(n, f) ?? [] { k.press(c) } }
        for (o, w) in zip(on, ways) where o { press(w, &k) }
        if player == 1 {
            if PadButton.a.isPressed(g) { press("joy2 fire", &k) }
            if PadButton.b.isPressed(g) { press("joy2 fire 2", &k) }
            return
        }
        let map = game?.padButtons ?? s.padButtons
        for b in PadButton.allCases where b.isPressed(g) { if let n = map[b.rawValue] { press(n, &k) } }
    }
    private func axis(_ p: OpaquePointer, _ a: SDL_GamepadAxis) -> Double { Double(SDL_GetGamepadAxis(p, a)) / 32767 }
}

extension PadButton {
    /// (By where they are, and not what they're called.)
    func isPressed(_ g: OpaquePointer) -> Bool {
        let button = switch self {
        case .a: SDL_GAMEPAD_BUTTON_SOUTH
        case .b: SDL_GAMEPAD_BUTTON_EAST
        case .x: SDL_GAMEPAD_BUTTON_WEST
        case .y: SDL_GAMEPAD_BUTTON_NORTH
        case .leftShoulder: SDL_GAMEPAD_BUTTON_LEFT_SHOULDER
        case .rightShoulder: SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER
        case .menu: SDL_GAMEPAD_BUTTON_START
        case .options: SDL_GAMEPAD_BUTTON_BACK
        case .leftTrigger, .rightTrigger: SDL_GAMEPAD_BUTTON_INVALID
        }
        return switch self {
        case .leftTrigger: SDL_GetGamepadAxis(g, SDL_GAMEPAD_AXIS_LEFT_TRIGGER) > 16384
        case .rightTrigger: SDL_GetGamepadAxis(g, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) > 16384
        default: SDL_GetGamepadButton(g, button)
        }
    }
}
