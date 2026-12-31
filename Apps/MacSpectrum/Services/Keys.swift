#if os(macOS)
import Carbon.HIToolbox
#endif
import Foundation
import SinclairKit

/// How the Mac's keys become a Sinclair's.
enum KeyboardMode: String, CaseIterable, Identifiable {
    /// What's typed is what the Mac's keys say, whichever keys the computer needed for it.
    case characters
    /// Each key's the one in the same place.
    case positions
    var id: Self { self }
    var name: String { self == .characters ? "What the \(Platform.computer)’s keys say" : "Where they are" }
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
}
