import CSinclair
import Foundation

public struct SinclairError: LocalizedError, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

public struct Picture: Sendable {
    /// The size depends on the model, and can change when it does.
    public var width = 0, height = 0
    /// How wide a pixel is for its height, on the television.
    public var aspect: Float = 1
    /// RGBA, a byte each.
    public var pixels: [UInt32] = []
    public var number: UInt64 = 0
    public init() {}
}

public enum Family: String, Sendable { case zx81, spectrum, ql }

/// A computer Sinclair made, as the core describes it.
public struct Model: Sendable, Identifiable, Hashable {
    public let id: String, name: String, year: Int, family: Family, about: String
    public static let all: [Model] = ((try? Sinclair.command("models")) as? [[String: Any]] ?? []).map {
        Model(id: $0["id"] as? String ?? "", name: $0["name"] as? String ?? "", year: $0["year"] as? Int ?? 0,
              family: Family(rawValue: $0["family"] as? String ?? "") ?? .spectrum, about: $0["about"] as? String ?? "")
    }
    public static func named(_ id: String) -> Model? { all.first { $0.id == id } }
    public static let standard = named("48k")!
}

/// What a person's holding: ten rows of eight keys, a bit set for one that's down
/// (rows 8 and 9 are joysticks: up, down, left, right, fire and second fire from bit 0), and a mouse.
public struct Keys: Sendable, Equatable {
    public var rows = [UInt8](repeating: 0, count: 10)
    /// These count the mouse's steps, going round.
    public var mouseX: UInt8 = 0, mouseY: UInt8 = 0
    /// Left is bit 0, right bit 1.
    public var buttons: UInt8 = 0
    public init() {}
    public init(_ codes: some Sequence<UInt8>) { for c in codes { press(c) } }
    /// A key's code is its row times 16, and its bit.
    public mutating func press(_ code: UInt8) { rows[Int(code >> 4)] |= 1 << (code & 7) }
    public func union(_ o: Keys) -> Keys { var k = self; for i in 0..<10 { k.rows[i] |= o.rows[i] }; k.buttons |= o.buttons; return k }
    var bytes: [UInt8] { rows + [mouseX, mouseY, buttons] }

    /// A key by the name the core has for it. It can be several of the machine's at once, as DELETE is CAPS SHIFT and 0.
    public struct Named: Sendable, Identifiable, Hashable { public let name: String, codes: [UInt8]; public var id: String { name } }
    private static let families: [Family: [Named]] = Dictionary(uniqueKeysWithValues: [("zx81", Family.zx81), ("48k", .spectrum), ("ql", .ql)].map { id, f in
        (f, ((try? Sinclair.command("keys", ["model": id])) as? [[String: Any]] ?? []).map { Named(name: $0["name"] as? String ?? "", codes: ($0["codes"] as? [Int] ?? []).map(UInt8.init)) })
    })
    private static let byName = families.mapValues { l in Dictionary(l.map { ($0.name, $0.codes) }, uniquingKeysWith: { a, _ in a }) }
    /// Every key a family's machines have.
    public static func named(_ f: Family) -> [Named] { families[f] ?? [] }
    public static func codes(_ name: String, _ f: Family) -> [UInt8]? { byName[f]?[name.lowercased()] }

    private static let characters: [Family: [Character: [UInt8]]] = Dictionary(uniqueKeysWithValues: [("zx81", Family.zx81), ("48k", .spectrum), ("ql", .ql)].map { id, f in
        let all = (32..<127).map { Character(UnicodeScalar($0)) } + ["£"]
        let l = (try? Sinclair.command("character", ["text": String(all), "model": id])) as? [Any] ?? []
        var d: [Character: [UInt8]] = [:]
        for (c, s) in zip(all, l) { if let k = (s as? [String: Any])?["codes"] as? [Int] { d[c] = k.map(UInt8.init) } }
        return (f, d)
    })
    /// The keys that together type a character, if one press does.
    public static func stroke(_ c: Character, _ f: Family) -> [UInt8]? { characters[f]?[c] }
}

public struct Lights: OptionSet, Sendable, Hashable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }
    /// Drives are discs, or the QL's or Interface 1's Microdrives.
    public static let tape = Lights(rawValue: 1), recording = Lights(rawValue: 2), driveA = Lights(rawValue: 4), driveB = Lights(rawValue: 8)
    public static let writing = Lights(rawValue: 16), typing = Lights(rawValue: 32), motor = Lights(rawValue: 64), loadingTape = Lights(rawValue: 128), network = Lights(rawValue: 256)
}

/// A Sinclair computer: the Rust core's session. Not thread-safe: use it from one thread at a time.
public final class Sinclair: @unchecked Sendable {
    public enum Stop: Int32, Sendable { case ran, frame, debugger }
    public static let thumbnailSize = (width: Int(ZX_THUMB_WIDTH), height: Int(ZX_THUMB_HEIGHT))

    private let s: OpaquePointer

    /// `roms` is the folder they're in.
    public init(roms: URL, model: String = "48k") throws {
        var error: UnsafeMutablePointer<CChar>?
        guard let made = zx_new(roms.path, model, &error) else { throw SinclairError(Self.take(error) ?? "The computer couldn’t start.") }
        s = made
    }

    deinit { zx_free(s) }

    private static func take(_ p: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p else { return nil }
        defer { zx_string_free(p) }
        return String(cString: p)
    }

    public func run(cycles: UInt64) -> Stop { Stop(rawValue: zx_run(s, cycles)) ?? .ran }
    /// Runs several on one network wire, together, for some seconds.
    public static func run(_ machines: [Sinclair], seconds: Double) -> [Stop] {
        var stops = [Int32](repeating: 0, count: machines.count)
        machines.map { Optional($0.s) }.withUnsafeBufferPointer { zx_run_together($0.baseAddress, $0.count, seconds, &stops) }
        return stops.map { Stop(rawValue: $0) ?? .ran }
    }
    public var now: UInt64 { zx_now(s) }
    /// The CPU's clock, and its clocks in a frame. They change with the model.
    public var hz: Double { Double(zx_hz(s)) }
    public var frameCycles: UInt64 { zx_frame_cycles(s) }
    public var model: Model { (object("machine")["model"] as? String).flatMap(Model.named) ?? .standard }

    public func picture() -> Picture {
        var p = Picture()
        if let px = zx_frame(s, &p.number, &p.width, &p.height, &p.aspect) { p.pixels = Array(UnsafeBufferPointer(start: px, count: p.width * p.height)) }
        return p
    }

    public func takeAudio(_ buffer: inout [Int16]) -> Int {
        buffer.withUnsafeMutableBufferPointer { zx_audio(s, $0.baseAddress!, $0.count) }
    }
    /// How loud each channel's been since last asked, 0 to 1: three of the sound chip's, and the beeper.
    public func levels() -> [Float] {
        var l: [Float] = [0, 0, 0, 0]
        zx_levels(s, &l)
        return l
    }

    public func input(_ k: Keys) { zx_input(s, k.bytes) }
    public var lights: Lights { Lights(rawValue: zx_lights(s)) }
    /// Waiting on a tape or typing, that nobody would mind hurrying.
    public var isLoading: Bool { zx_is_loading(s) }
    public func driveWrites(_ drive: Int) -> UInt64 { zx_drive_writes(s, UInt32(drive)) }
    /// The file for what's in a drive.
    public func driveImage(_ drive: Int) -> Data? {
        var n = 0
        guard let p = zx_drive_image(s, UInt32(drive), &n) else { return nil }
        defer { zx_bytes_free(p, n) }
        return Data(bytes: p, count: n)
    }
    public var printed: UInt64 { zx_printed(s) }
    public var screenText: String { Self.take(zx_screen_text(s)) ?? "" }

    // MARK: Commands

    private static func command(_ s: OpaquePointer?, _ name: String, _ arguments: [String: Any]) throws -> Any {
        let json = try JSONSerialization.data(withJSONObject: arguments)
        let reply = take(zx_command(s, name, String(decoding: json, as: UTF8.self))) ?? "{}"
        let r = try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any] ?? [:]
        if let e = r["error"] as? String { throw SinclairError(e) }
        return r["ok"] ?? NSNull()
    }

    @discardableResult
    public func command(_ name: String, _ arguments: [String: Any] = [:]) throws -> Any { try Self.command(s, name, arguments) }
    public func object(_ name: String, _ arguments: [String: Any] = [:]) -> [String: Any] {
        (try? command(name, arguments)) as? [String: Any] ?? [:]
    }
    public func list(_ name: String, _ arguments: [String: Any] = [:]) -> [[String: Any]] {
        (try? command(name, arguments)) as? [[String: Any]] ?? []
    }
    /// The few commands that don't need a machine: "look", "models", "keys" and "character".
    @discardableResult
    public static func command(_ name: String, _ arguments: [String: Any] = [:]) throws -> Any { try command(nil, name, arguments) }

    /// Memory as the CPU sees it, then what's paged out: "regions" says where.
    public func peek(_ address: UInt32, _ count: Int) -> [UInt8] {
        var b = [UInt8](repeating: 0, count: count)
        zx_peek(s, address, &b, count)
        return b
    }
    @discardableResult
    public func poke(_ address: UInt32, _ bytes: [UInt8]) -> Bool { zx_poke(s, address, bytes, bytes.count) }

    // MARK: States

    public func saveState() -> Data {
        var n = 0
        guard let p = zx_save_state(s, &n) else { return Data() }
        defer { zx_bytes_free(p, n) }
        return Data(bytes: p, count: n)
    }
    public func loadState(_ d: Data) throws {
        let e = d.withUnsafeBytes { zx_load_state(s, $0.bindMemory(to: UInt8.self).baseAddress!, $0.count) }
        if let e = Self.take(e) { throw SinclairError(e) }
    }

    public func thumbnail(_ index: Int) -> (at: UInt64, pixels: [UInt32]) {
        var p = [UInt32](repeating: 0, count: Self.thumbnailSize.width * Self.thumbnailSize.height)
        return (zx_thumbnail(s, index, &p), p)
    }
}
