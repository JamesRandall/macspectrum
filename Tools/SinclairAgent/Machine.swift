import SinclairKit
import Foundation

/// What agent tools and the debug adapter drive: a computer of their own, or the app's.
/// `HeadlessMachine` below is the whole of it done simply.
///
/// An app has to have what's in the protocol's first part; the rest has a default, in the
/// extension after it. If it can make movies, it's an `AgentRecorder` as well.
public protocol AgentMachine: AnyObject {
    /// Uses the computer between slices of emulation.
    func use<T>(_ body: @escaping (Sinclair) throws -> T) throws -> T
    /// One of the core's commands. (An app has files to look after, for some.)
    func command(_ name: String, _ a: [String: Any]) throws -> Any
    /// Runs on for up to so many emulated seconds, holding these keys, paused or not; then it's as it was.
    /// Returns why the debugger stopped it, if it did.
    ///
    /// `input.mouseX` and `mouseY` are how far to move the mouse from where it is, right and down
    /// (-1 is 255), once: add them to the counts being given to `Sinclair.input`, and keep those.
    func advance(seconds: Double, input: Keys?) throws -> [String: Any]?
    /// The computer's its own to run, between calls. (An app can be paused.)
    func setRunning(_ running: Bool) throws
    var isRunning: Bool { get }
    /// Runs at its own speed for as long as `going` says (it’s asked many
    /// times a second), or until it’s stopped. Returns why the debugger did.
    func runOn(while going: () -> Bool) throws -> [String: Any]?
    /// Ends an `advance` early.
    func interrupt()
    /// Puts in a tape, disc, cartridge or program, as the user would, with the core's options for `open`.
    /// With "paused" true among them, a computer that was held still is left so: otherwise what's
    /// been asked to stop where it starts would have gone by before anyone was watching.
    func open(_ path: String, _ options: [String: Any]) throws -> Any

    // MARK: With defaults

    /// Every computer that's on, for the tools' `machine` argument, the usual one first.
    /// The default's this one, alone: only an app with a network has more.
    var machines: [AgentComputer] { get }
    /// Swaps it for another model, switched on. The default gives the core "set_machine".
    /// For an app that has more to do, such as remembering which.
    func setModel(_ id: String) throws
}
extension AgentMachine {
    public func command(_ name: String, _ a: [String: Any]) throws -> Any { try use { try $0.command(name, a) } }
}

/// One of the computers that are on.
public struct AgentComputer {
    /// How tools ask for it: short, and the same for as long as it's on. Its name does too.
    public let id: String
    public let name: String
    public let machine: AgentMachine
    public init(id: String, name: String, machine: AgentMachine) { (self.id, self.name, self.machine) = (id, name, machine) }
}

extension AgentMachine {
    public var machines: [AgentComputer] {
        [AgentComputer(id: "1", name: (try? use { $0.model.name }) ?? "Sinclair", machine: self)]
    }
    public func setModel(_ id: String) throws { _ = try use { try $0.command("set_machine", ["model": id]) } }
}

/// An `AgentMachine` that can make movies: start_recording and stop_recording use it.
public protocol AgentRecorder: AnyObject {
    /// Starts a movie, in emulated time so that it plays at the right speed. An .mp4 or a .mov, by its name.
    func startRecording(to file: URL) throws
    /// Finishes it, returning once the file's whole. Nil if nothing was being recorded.
    func stopRecording() throws -> URL?
}

/// A computer without a window, which only runs when asked.
public final class HeadlessMachine: AgentMachine, @unchecked Sendable {
    private let sinclair: Sinclair
    private let lock = NSRecursiveLock()
    /// What the mouse has counted to.
    private var mouse = Keys()

    /// `roms` is the folder they're in.
    public init(roms: URL, model: String = "48k") throws { sinclair = try Sinclair(roms: roms, model: model) }

    public func use<T>(_ body: @escaping (Sinclair) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        return try body(sinclair)
    }

    /// (From another thread, to stop a long run.)
    private var interrupted = false
    public func interrupt() { interrupted = true }

    public func advance(seconds: Double, input: Keys?) throws -> [String: Any]? {
        lock.lock(); defer { lock.unlock() }
        interrupted = false
        if var input {
            mouse.mouseX &+= input.mouseX
            mouse.mouseY &+= input.mouseY
            (input.mouseX, input.mouseY) = (mouse.mouseX, mouse.mouseY)
            sinclair.input(input)
        }
        defer { if input != nil { sinclair.input(mouse) } }
        let end = sinclair.now + UInt64(max(0, seconds) * sinclair.hz)
        var sound = [Int16](repeating: 0, count: 8192)
        while sinclair.now < end, !interrupted {
            let stop = sinclair.run(cycles: min(end - sinclair.now, sinclair.frameCycles))
            // (Nobody's listening, but it would pile up.)
            while sinclair.takeAudio(&sound) == sound.count {}
            if stop == .debugger { return sinclair.object("stop_reason") }
        }
        return nil
    }

    public func runOn(while going: () -> Bool) throws -> [String: Any]? {
        var next = Date()
        while going() {
            if let why = try advance(seconds: 1 / 50.0, input: nil) { return why }
            next += 1 / 50.0
            // (Tapes and typing go as fast as they can.)
            if try use({ $0.isLoading }) { next = Date(); continue }
            let wait = next.timeIntervalSinceNow
            if wait > 0 { Thread.sleep(forTimeInterval: wait) } else if wait < -0.5 { next = Date() }
        }
        return nil
    }

    public func setRunning(_ running: Bool) throws {
        if running { throw SinclairError("This computer has no window, so it only runs while a tool runs it: use “run”.") }
    }
    public var isRunning: Bool { false }

    public func open(_ path: String, _ options: [String: Any]) throws -> Any {
        try use { try $0.command("open", options.merging(["path": path]) { _, p in p }) }
    }
}

public enum AgentPaths {
    #if os(Linux)
    /// The XDG data folder's.
    public static var supportDirectory: String {
        let data = ProcessInfo.processInfo.environment["XDG_DATA_HOME"].flatMap { $0.hasPrefix("/") ? $0 : nil } ?? NSHomeDirectory() + "/.local/share"
        return data + "/MacSpectrum"
    }
    #else
    public static var supportDirectory: String {
        NSHomeDirectory() + "/Library/Application Support/MacSpectrum"
    }
    #endif

    /// The folder of ROMs: MACSPECTRUM_ROMS, beside this program in the app (or, on Linux, its share folder), or in the source tree.
    public static var roms: URL? {
        if let p = ProcessInfo.processInfo.environment["MACSPECTRUM_ROMS"], !p.isEmpty { return URL(fileURLWithPath: (p as NSString).expandingTildeInPath) }
        var up = (Bundle.main.executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0])).resolvingSymlinksInPath().deletingLastPathComponent()
        var places: [URL] = []
        for _ in 0..<9 {
            places += [up.appendingPathComponent("Resources/roms"), up.appendingPathComponent("resources/roms"), up.appendingPathComponent("share/roms")]
            up.deleteLastPathComponent()
        }
        return places.first { FileManager.default.fileExists(atPath: $0.appendingPathComponent("48.rom").path) }
    }
}
