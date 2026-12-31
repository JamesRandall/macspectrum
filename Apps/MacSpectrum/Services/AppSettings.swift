import Foundation
import Observation
import SinclairKit

/// What Settings remembers.
@MainActor @Observable
final class AppSettings {
    static let shared = AppSettings()
    /// Self-tests keep their settings (and files) apart from the user's.
    nonisolated static let selfTestFolder: URL? = ProcessInfo.processInfo.environment["MACSPECTRUM_SELFTEST"].map { URL(fileURLWithPath: $0) }
    nonisolated static var isSelfTest: Bool { selfTestFolder != nil }
    nonisolated(unsafe) static let store: UserDefaults = {
        #if os(Linux)
        guard isSelfTest else { return KeptDefaults(suiteName: nil)! }
        #else
        guard isSelfTest else { return .standard }
        #endif
        let d = UserDefaults(suiteName: "com.accidentalfish.macspectrum.selftest")!
        d.removePersistentDomain(forName: "com.accidentalfish.macspectrum.selftest")
        return d
    }()
    /// Application Support/MacSpectrum.
    nonisolated static let folder: URL = {
        let base = selfTestFolder?.appendingPathComponent("Support") ?? URL.applicationSupportDirectory.appendingPathComponent("MacSpectrum")
        try? FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
        return base
    }()
    nonisolated static func folder(_ name: String) -> URL {
        let u = folder.appendingPathComponent(name)
        try? FileManager.default.createDirectory(at: u, withIntermediateDirectories: true)
        return u
    }

    private static func get<T>(_ key: String, _ or: T) -> T { store.object(forKey: key) as? T ?? or }
    private static func set(_ key: String, _ v: Any?) { store.set(v, forKey: key) }

    // Picture and sound
    var displayStyle = DisplayStyle(rawValue: get("displayStyle", "")) ?? .crt { didSet { Self.set("displayStyle", displayStyle.rawValue) } }
    var monitor = Monitor(rawValue: get("monitor", "")) ?? .colour { didSet { Self.set("monitor", monitor.rawValue) } }
    var volume = get("volume", 0.7) { didSet { Self.set("volume", volume) } }
    var muted = get("muted", false) { didSet { Self.set("muted", muted) } }
    var stereo = get("stereo", true) { didSet { Self.set("stereo", stereo) } }
    var tapeSound = get("tapeSound", true) { didSet { Self.set("tapeSound", tapeSound) } }

    // Running
    var fastTape = get("fastTape", true) { didSet { Self.set("fastTape", fastTape) } }
    var fastDisc = get("fastDisc", false) { didSet { Self.set("fastDisc", fastDisc) } }
    var rewindEnabled = get("rewind", true) { didSet { Self.set("rewind", rewindEnabled) } }
    var pauseInBackground = get("pauseInBackground", false) { didSet { Self.set("pauseInBackground", pauseInBackground) } }
    var servesAgents = get("servesAgents", true) { didSet { Self.set("servesAgents", servesAgents) } }
    var recent: [String] = get("recent", []) { didSet { Self.set("recent", recent) } }

    // The hardware
    /// The model a new window has: the last one chosen.
    var model = get("model", "48k") { didSet { Self.set("model", model) } }
    /// What's been fitted to each model: the core's options by their ids. A new machine of that model has the same.
    private(set) var fitted: [String: [String: Any]] = (get("fitted", [String: Any]()) as [String: Any]).compactMapValues { $0 as? [String: Any] } { didSet { Self.set("fitted", fitted) } }
    func fit(_ model: String, _ option: String, _ value: Any?) { fitted[model, default: [:]][option] = value }

    // The keyboard, joysticks and mouse
    var keyboardMode = KeyboardMode(rawValue: get("keyboardMode", "")) ?? .characters { didSet { Self.set("keyboardMode", keyboardMode.rawValue) } }
    /// The keyboard's joystick keys are the joystick.
    var keyboardJoystick = get("keyboardJoystick", false) { didSet { Self.set("keyboardJoystick", keyboardJoystick) } }
    var joystickKeys: [String: UInt16] = (get("joystickKeys", [String: Int]()) as [String: Int]).mapValues { UInt16($0) }.merging(JoystickKey.standard) { a, _ in a } {
        didSet { Self.set("joystickKeys", joystickKeys.mapValues { Int($0) }) }
    }
    /// The user's own: by family, the Mac's key code to the name of a Sinclair key.
    var keyMaps: [String: [String: String]] = get("keyMaps", [:]) { didSet { Self.set("keyMaps", keyMaps) } }
    var padDirections = PadDirections(rawValue: get("padDirections", "")) ?? .joystick { didSet { Self.set("padDirections", padDirections.rawValue) } }
    /// What a game controller's buttons press, by the core's names for keys.
    var padButtons: [String: String] = get("padButtons", PadButton.standard) { didSet { Self.set("padButtons", padButtons) } }
    var mouseMode = MouseMode(rawValue: get("mouseMode", "")) ?? .off { didSet { Self.set("mouseMode", mouseMode.rawValue) } }

    func remember(_ u: URL) { recent = Array(([u.path] + recent.filter { $0 != u.path }).prefix(12)) }

    /// In the app, or the source tree's when run with `swift run`.
    nonisolated static func resource(_ name: String) -> URL? {
        #if os(Linux)
        return Files.shared(name, source: "resources/" + name) ?? Files.shared(name, source: "docs/" + name)
        #else
        if let u = Bundle.main.resourceURL?.appendingPathComponent(name), FileManager.default.fileExists(atPath: u.path) { return u }
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../..").standardized
        return ["resources/\(name)", "docs/\(name)"].map { root.appendingPathComponent($0) }.first { FileManager.default.fileExists(atPath: $0.path) }
        #endif
    }
    nonisolated static func makeComputer(_ model: String) throws -> Sinclair {
        guard let roms = resource("roms") else { throw SinclairError("The computers’ ROMs are missing from the app: please reinstall MacSpectrum.") }
        return try Sinclair(roms: roms, model: model)
    }

    /// As the core's "options" takes them.
    var options: [String: Any] { ["tapeSound": tapeSound, "fastLoad": fastTape, "fastDisc": fastDisc, "stereo": stereo, "rewind": rewindEnabled] }
}

enum DisplayStyle: String, CaseIterable, Identifiable {
    case sharp, smooth, crt
    var id: Self { self }
    var name: String {
        switch self {
        case .sharp: "Sharp Pixels"
        case .smooth: "Smooth"
        case .crt: "CRT"
        }
    }
}

enum Monitor: String, CaseIterable, Identifiable {
    case colour, blackAndWhite, green, amber
    var id: Self { self }
    var name: String {
        switch self {
        case .colour: "Colour"
        case .blackAndWhite: "Black and White"
        case .green: "Green Screen"
        case .amber: "Amber Screen"
        }
    }
    /// White, on its phosphor.
    var tint: (Float, Float, Float) {
        switch self {
        case .colour, .blackAndWhite: (0.96, 0.98, 1)
        case .green: (0.25, 1, 0.38)
        case .amber: (1, 0.69, 0.1)
        }
    }
}

enum MouseMode: String, CaseIterable, Identifiable {
    case off, capture, follow
    var id: Self { self }
    var name: String {
        switch self {
        case .off: "Off"
        case .capture: "Capture When Clicked"
        case .follow: "Follow the Pointer"
        }
    }
}
