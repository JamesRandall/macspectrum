#if canImport(CoreGraphics)
import CoreGraphics
#endif
import Foundation
import SinclairKit

public protocol ToolProvider: AnyObject {
    var toolList: [[String: Any]] { get }
    func call(_ name: String, _ arguments: [String: Any]) -> [String: Any]
}

public func textResult(_ s: String) -> [String: Any] { ["content": [["type": "text", "text": s]]] }
public func errorResult(_ s: String) -> [String: Any] { ["content": [["type": "text", "text": s]], "isError": true] }
func imageResult(_ png: Data, _ text: String) -> [String: Any] {
    ["content": [["type": "image", "data": png.base64EncodedString(), "mimeType": "image/png"], ["type": "text", "text": text]]]
}

public let agentInstructions = """
MacSpectrum is every computer Sinclair made, with a full debugger: the ZX80, ZX81 and Timex Sinclair 1000 (Z80, black and white), the ZX Spectrum 16K, 48K, \
Spectrum+, 128, +2, +2A and +3 (Z80, colour), and the QL (68008, SuperBASIC, Microdrives). models lists them, set_machine changes to one and fits add-ons to it. \
Type at it with type_text, hold keys with press_keys, load tapes, discs, Microdrive cartridges, snapshots, BASIC and Z80 source with open, let it run with run, \
and look at it with read_screen (the text) or screenshot. Write whole programs with set_listing (BASIC) or open on an .asm file (Z80 machine code, with source-level debugging). \
BASIC programs have a debugger of their own: the basic_ tools. \
Everything is exact and repeatable: keep and restore take instant snapshots, and rewind, step_back and reverse_continue go back in time. \
Addresses can be numbers, hex strings ("$C000", "0xC000"), symbols, or expressions ("hl + 2"); the ROM's routines may be named already (find_symbols looks). \
On the Z80 machines, addresses from $10000 up are memory whatever's paged in: regions says what's where. The QL's go up to $FFFFF. \
A stopped computer stays stopped until continue, step or run. With several on a network, `machine` says which one a tool's for.
"""

/// What's remembered about a computer between calls.
final class AgentSession {
    let machine: AgentMachine
    let basic = BasicPoints()
    /// Only tools run it, so that nothing happens between them.
    var held = false
    /// The debugger stopped it, the last time it was run.
    private(set) var isStopped = false
    init(_ m: AgentMachine) { machine = m }

    func command(_ name: String, _ a: [String: Any] = [:]) throws -> Any { try machine.use { try $0.command(name, a) } }

    /// Where it is now, in a line or two.
    func place(_ why: [String: Any]?) throws -> [String: Any] {
        let s = try machine.use { s -> String in
            let st = s.object("status")
            let d = s.list("disassemble", ["count": 1]).first ?? [:]
            let place = (st["place"] as? String).map { " (\($0))" } ?? ""
            let line = (st["basicLine"] as? Int).flatMap { $0 > 0 ? ", BASIC line \($0)" : nil } ?? ""
            return "\(SinclairTools.hex(st["pc"]))\(place): \(d["text"] as? String ?? "")\nframe \(st["frame"] ?? 0), \(String(format: "%.3f", st["seconds"] as? Double ?? 0)) s\(line)"
        }
        let head = (why?["text"] as? String).map { $0 + "\n" } ?? ""
        return textResult(head + s)
    }

    func run(_ seconds: Double, keys: [String]? = nil) throws -> [String: Any]? {
        let input = try keys.map { l -> Keys in
            let f = try machine.use { $0.model.family }
            return Keys(try l.flatMap { n -> [UInt8] in
                // (Forgivingly, as the core is.)
                guard let k = Keys.codes(n, f) ?? Self.others[n.lowercased()].flatMap({ l in l.lazy.compactMap { Keys.codes($0, f) }.first }) else {
                    throw SinclairError("“\(n)” isn’t a key here. They’re: \(Keys.named(f).map(\.name).joined(separator: ", ")).")
                }
                return k
            })
        }
        return try advance(min(max(seconds, 0), 600), input)
    }
    func advance(_ seconds: Double, _ input: Keys?) throws -> [String: Any]? {
        let why = try basic.advance(machine, seconds, input: input)
        isStopped = why != nil
        return why
    }
    /// Keeps an app's computer still but for what's done here, then lets it go on as it was. If it ran by
    /// itself in between, it could meet a breakpoint that nobody would hear of.
    func holding<T>(_ body: () throws -> T) throws -> T {
        guard machine.isRunning else { return try body() }
        try machine.setRunning(false)
        isStopped = false
        defer { if !isStopped, !held { try? machine.setRunning(true) } }
        return try body()
    }
    private static let others = ["shift": ["caps shift"], "caps": ["caps shift"], "caps shift": ["shift"], "symbol": ["symbol shift"], "sym": ["symbol shift"], "ctrl": ["control"], "escape": ["esc"],
                                 "return": ["enter"], "newline": ["enter"], "backspace": ["delete"], "rubout": ["delete"], "fire": ["joy fire"], "joy fire 1": ["joy fire"], " ": ["space"], "extended mode": ["extend mode"]]

    /// Sets a step going, and waits for it. Nil if it didn't get there, and has been left where it is.
    func go(_ a: [String: Any]) throws -> [String: Any]? {
        if machine.isRunning { try machine.setRunning(false) }
        return try basic.without(machine) {
            _ = try command("step", a)
            let why = try machine.advance(seconds: (a["timeout"] as? NSNumber)?.doubleValue ?? 10, input: nil)
            if why == nil { _ = try command("cancel_step") }
            return why
        }
    }
    func step(_ a: [String: Any]) throws -> [String: Any] { try place(try go(a) ?? ["text": "It hasn’t got there yet, and has been left where it is."]) }
}

/// The tools agents get. Most are the core's own commands, described.
public final class SinclairTools: ToolProvider {
    typealias Args = [String: Any]
    struct Tool {
        let name: String
        let about: String
        var properties: [String: [String: Any]] = [:]
        var required: [String] = []
        let run: (AgentSession, Args) throws -> [String: Any]
    }

    let machine: AgentMachine
    private var sessions: [ObjectIdentifier: AgentSession] = [:]
    private let lock = NSLock()

    public init(machine: AgentMachine) { self.machine = machine }

    /// The tools for one of the computers: the first, if it doesn't matter.
    private func session(_ which: String?) throws -> AgentSession {
        let l = machine.machines
        var m = l.first?.machine ?? machine
        if let which {
            guard let found = l.first(where: { $0.id == which }) ?? l.first(where: { $0.name.lowercased() == which.lowercased() }) else {
                throw SinclairError("There’s no machine “\(which)”. There’s: \(l.map { "\($0.id) (\($0.name))" }.joined(separator: ", ")).")
            }
            m = found.machine
        }
        lock.lock(); defer { lock.unlock() }
        // (Those that have been switched off are forgotten.)
        let on = Set(l.map { ObjectIdentifier($0.machine) } + [ObjectIdentifier(m)])
        sessions = sessions.filter { on.contains($0.key) }
        if let s = sessions[ObjectIdentifier(m)] { return s }
        let s = AgentSession(m)
        sessions[ObjectIdentifier(m)] = s
        return s
    }

    private static let which: [String: Any] = ["type": "string", "description": "Which computer, if there are several: an id or name from machines"]
    public var toolList: [[String: Any]] {
        (Self.tools + Self.basicTools).map { t in
            var p = t.properties
            if t.name != "machines", t.name != "models" { p["machine"] = Self.which }
            return ["name": t.name, "description": t.about, "inputSchema": ["type": "object", "properties": p, "required": t.required] as [String: Any]]
        }
    }

    public func call(_ name: String, _ arguments: [String: Any]) -> [String: Any] {
        guard let t = Self.byName[name] else { return errorResult("There’s no tool called “\(name)”.") }
        var a = arguments.filter { !($0.value is NSNull) }
        if let missing = t.required.first(where: { a[$0] == nil }) { return errorResult("\(name) needs “\(missing)”.") }
        do {
            let which = a.removeValue(forKey: "machine").map { "\($0)" }
            if name == "machines" { return Self.list(machine.machines) }
            let s = try session(which), whole = absolutePaths(name, a)
            return try Self.running.contains(name) ? s.holding { try t.run(s, whole) } : t.run(s, whole)
        } catch { return errorResult(error.localizedDescription) }
    }

    /// The tools that let it run for a while, perhaps in several goes.
    private static let running: Set = ["run", "run_until_idle", "type_text", "press_keys", "play", "mouse"]

    // MARK: Helpers

    static func text(_ d: String) -> [String: Any] { ["type": "string", "description": d] }
    static func number(_ d: String) -> [String: Any] { ["type": "number", "description": d] }
    static func flag(_ d: String) -> [String: Any] { ["type": "boolean", "description": d] }
    static func address(_ d: String) -> [String: Any] { ["type": ["string", "integer"], "description": d + " A number, hex, a symbol or an expression."] }
    static func choice(_ d: String, _ c: [String]) -> [String: Any] { ["type": "string", "enum": c, "description": d] }
    static let modelIDs = Model.all.map(\.id)
    static let keyNames: [String: Any] = ["type": "array", "items": ["type": "string"],
                                          "description": "Keys to hold, together: letters, digits, enter, space, delete, up, down, left, right, joy up, joy fire, joy2 up…; on a ZX80, ZX81 or QL shift; on a Spectrum caps shift, symbol shift, break, edit; on a QL control, alt, esc, f1 to f5. A mistake is answered with a list of them"]

    static func double(_ v: Any?) -> Double? { (v as? NSNumber)?.doubleValue }
    static func hex(_ v: Any?) -> String { String(format: "$%04X", UInt32(truncatingIfNeeded: (v as? NSNumber)?.int64Value ?? 0)) }
    static func bytes(_ hex: Any?) -> [UInt8] {
        let b = Array((hex as? String ?? "").utf8)
        return stride(from: 0, to: b.count & ~1, by: 2).compactMap { UInt8(String(decoding: b[$0..<$0 + 2], as: UTF8.self), radix: 16) }
    }

    /// JSON, with addresses as people write them.
    static func pretty(_ v: Any) -> [String: Any] {
        let keys: Set = ["address", "pc", "function", "sp", "target", "load", "entry"]
        func tidy(_ v: Any, _ key: String?) -> Any {
            if let d = v as? [String: Any] {
                // (A BASIC breakpoint's address is a line. A region's start is an address.)
                let basic = d["kind"] as? String == "basic", region = d["writable"] != nil
                return Dictionary(uniqueKeysWithValues: d.map { ($0.key, tidy($0.value, basic && $0.key == "address" ? nil : region && ($0.key == "start" || $0.key == "length") ? "address" : $0.key)) })
            }
            if let a = v as? [Any] { return a.map { tidy($0, key == "addresses" ? "address" : nil) } }
            if let key, keys.contains(key), let n = v as? NSNumber { return hex(n) }
            return v
        }
        let t = tidy(v, nil)
        guard JSONSerialization.isValidJSONObject(t), let d = try? JSONSerialization.data(withJSONObject: t, options: [.sortedKeys, .withoutEscapingSlashes, .prettyPrinted]) else {
            return textResult(t is NSNull ? "Done." : "\(t)")
        }
        return textResult(String(decoding: d, as: UTF8.self))
    }

    /// Every register, in the order people have them: the Z80's, or the QL's 68008's.
    static func registers(_ r: [String: Any]) -> String {
        let is68k = r["d0"] != nil
        let rows = is68k ? [(0..<8).map { "d\($0)" }, (0..<8).map { "a\($0)" }, ["pc", "sr", "usp", "ssp"]]
            : [["pc", "sp", "af", "bc", "de", "hl"], ["ix", "iy", "af'", "bc'", "de'", "hl'"], ["i", "r"]]
        var left = r
        var out = rows.map { l in
            l.compactMap { n in left.removeValue(forKey: n).map { v in "\(n)=" + (v is NSNumber ? (is68k && n != "sr" ? String(format: "$%08X", UInt32(truncatingIfNeeded: (v as! NSNumber).int64Value)) : hex(v)) : "\(v)") } }.joined(separator: " ")
        }
        out.append(left.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: " "))
        return out.filter { !$0.isEmpty }.joined(separator: "\n")
    }

    /// A ZX Printer's rows, as they'd be on the paper, twice the size.
    static func paper(_ dots: [UInt8]) -> Data? {
        let rows = dots.count / 32
        guard rows > 0 else { return nil }
        // (Paper's as long as you like; a picture isn't.)
        let from = max(0, rows - 2000), margin = 8, width = 256 + margin * 2, height = rows - from + margin * 2
        var px = [UInt32](repeating: 0xFFF0_F0F0, count: width * 2 * height * 2)
        for y in 0..<(rows - from) {
            for x in 0..<256 where dots[(from + y) * 32 + x >> 3] >> (7 - x & 7) & 1 != 0 {
                for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] { px[((y + margin) * 2 + j) * width * 2 + (x + margin) * 2 + i] = 0xFF30_2828 }
            }
        }
        return CGImage.pixels(px, width: width * 2, height: height * 2)?.png
    }

    static func list(_ l: [AgentComputer]) -> [String: Any] {
        pretty(l.map { m -> [String: Any] in
            var d: [String: Any] = ["id": m.id, "name": m.name, "running": m.machine.isRunning]
            if let id = try? m.machine.use({ $0.model.id }) { d["model"] = id }
            return d
        })
    }

    static func passes(_ name: String, _ about: String, _ properties: [String: [String: Any]] = [:], required: [String] = [], command: String? = nil) -> Tool {
        Tool(name: name, about: about, properties: properties, required: required) { t, a in pretty(try t.command(command ?? name, a)) }
    }

    private static let byName = Dictionary(uniqueKeysWithValues: (tools + basicTools).map { ($0.name, $0) })

    // MARK: The tools

    static let tools: [Tool] = [
        passes("status", "What the computer's doing: which model it is and what's fitted, where the program is, time, tape, discs or Microdrives, and which line of BASIC is running."),
        Tool(name: "models", about: "The computers there are: every one Sinclair made.") { _, _ in pretty(try Sinclair.command("models")) },
        Tool(name: "machines", about: "The computers that are on: there can be several, on a network. Give one's id as `machine` to any other tool; without it, they're for the first.") { t, _ in list(t.machine.machines) },
        Tool(name: "open", about: "Load and start a file, on whichever model it needs: a tape (tap, tzx, csw, wav), disc (dsk, or trd, scl, mgt for add-on disc interfaces), Microdrive cartridge (mdr, or mdv for the QL), snapshot (sna, z80, szx; or p, 81 and o for the ZX81 and ZX80), ROM cartridge (rom), BASIC program as text (bas), Z80 source (asm, assembled with its symbols), machine code (bin) or a zip of one. A tape or disc is loaded as a person would, which takes a while: use run_until_idle or run, then read_screen.",
             properties: ["path": text("The file"), "start": flag("Restart the computer and start it (the default); false only puts a tape, disc or cartridge in"), "drive": number("For a disc or cartridge: 0 is the first drive, 1 the second"),
                          "model": choice("Which computer to use (whichever it needs, or the one that's on)", modelIDs), "member": text("For a zip: which file in it"),
                          "address": number("For machine code: where it goes (32768)"), "entry": number("For machine code: where it starts (its first byte)"),
                          "stopAtStart": flag("For source: stop at its first instruction")], required: ["path"]) { t, a in
            var a = a
            if t.held { a["paused"] = true }
            let r = try t.machine.open(a["path"] as? String ?? "", a)
            if t.held { try t.machine.setRunning(false) }
            return pretty(r)
        },
        Tool(name: "power_cycle", about: "Switch the computer off and on again, or swap it for another model. BASIC takes a few seconds to be ready.",
             properties: ["model": choice("Which computer (the same one)", modelIDs)]) { t, a in
            if let m = a["model"] as? String, try t.machine.use({ $0.model.id }) != m {
                try t.machine.setModel(m)
                return textResult("It’s a \(Model.named(m)?.name ?? m) now, just switched on.")
            }
            _ = try t.command("power_cycle"); return textResult("Switched off and on again.")
        },
        passes("reset", "Press the reset button. (Models that hadn't one have it here.)"),
        Tool(name: "run", about: "Let the computer run for some emulated seconds. Says so if a breakpoint stops it first.",
             properties: ["seconds": number("How long (1)")]) { t, a in
            try t.place(try t.run(double(a["seconds"]) ?? 1))
        },
        Tool(name: "run_until_idle", about: "Run until nothing's loading or being typed, and the text on the screen has stayed the same for a second (or five, if there are no words on it): a program that's waiting for someone, usually. Then gives the screen's text.",
             properties: ["max": number("The most emulated seconds to run (60, up to 600)")]) { t, a in
            var still = 0.0, last = "", gone = 0.0
            let most = min(double(a["max"]) ?? 60, 600)
            while gone < most {
                if let why = try t.run(0.1) { return try t.place(why) }
                gone += 0.1
                let (busy, now) = try t.machine.use { ($0.isLoading || !$0.lights.isDisjoint(with: [.typing, .loadingTape, .motor]), $0.screenText) }
                still = busy || now != last ? 0 : still + 0.1
                last = now
                // (A screen with no words is usually about to have some: a Spectrum testing its memory, say.)
                if still >= (now.contains { $0.isLetter || $0.isNumber } ? 0.95 : 5) { return textResult(now.trimmingCharacters(in: .newlines)) }
            }
            return try t.place(["text": "It’s still busy after \(Int(most)) seconds."])
        },
        Tool(name: "type_text", about: "Type at the keyboard, then run on until it's all been typed and for a moment after, and give the screen's text. End a line with \\n for ENTER. Write BASIC in full (PRINT \"HELLO\"): where the machine has a key for each keyword, that's what's pressed.",
             properties: ["text": text("What to type"), "after": number("Emulated seconds to run on afterwards (0.5)")], required: ["text"]) { t, a in
            let what = a["text"] as? String ?? ""
            _ = try t.command("type", ["text": what])
            for _ in 0..<(100 + what.count * 5) {
                if let why = try t.run(0.1) { return try t.place(why) }
                if try t.machine.use({ !$0.lights.contains(.typing) }) { break }
            }
            if let why = try t.run(double(a["after"]) ?? 0.5) { return try t.place(why) }
            return textResult(try t.machine.use { $0.screenText.trimmingCharacters(in: .newlines) })
        },
        passes("stop_typing", "Give up whatever's still being typed."),
        Tool(name: "press_keys", about: "Hold keys (or a joystick: joy up, joy fire…) for a time, let go, then run on for a moment. For games.",
             properties: ["keys": keyNames, "seconds": number("How long to hold them (0.1)"), "after": number("How long to run on afterwards (0.1)")], required: ["keys"]) { t, a in
            let why = try t.run(double(a["seconds"]) ?? 0.1, keys: a["keys"] as? [String] ?? [])
            return try t.place(try why ?? t.run(double(a["after"]) ?? 0.1))
        },
        Tool(name: "play", about: "A sequence of keys in one go, for menus and games.",
             properties: ["steps": ["type": "array", "items": ["type": "object", "properties": ["keys": keyNames, "seconds": number("How long (0.1)")]] as [String: Any],
                                    "description": "In order; no keys is a wait"]], required: ["steps"]) { t, a in
            for s in a["steps"] as? [[String: Any]] ?? [] {
                if let why = try t.run(double(s["seconds"]) ?? 0.1, keys: s["keys"] as? [String] ?? []) { return try t.place(why) }
            }
            return try t.place(try t.run(0.1))
        },
        Tool(name: "mouse", about: "Move the mouse and hold its buttons, for programs that use one. The computer has to have a mouse fitted: options_fitted lists what it can have.",
             properties: ["x": number("Steps to the right (left if negative)"), "y": number("Steps down (up if negative)"), "left": flag("Hold the left button"), "right": flag("Hold the right button"),
                          "seconds": number("How long to hold them after it's moved (0.1)")]) { t, a in
            var x = Int(double(a["x"]) ?? 0), y = Int(double(a["y"]) ?? 0)
            guard abs(x) <= 4096, abs(y) <= 4096 else { throw SinclairError("That’s too far.") }
            var k = Keys()
            k.buttons = (a["left"] as? Bool == true ? 1 : 0) | (a["right"] as? Bool == true ? 2 : 0)
            // A little each frame, as a hand would: programs lose count of big jumps.
            while x != 0 || y != 0 {
                let (dx, dy) = (min(8, max(-8, x)), min(8, max(-8, y)))
                (x, y) = (x - dx, y - dy)
                (k.mouseX, k.mouseY) = (UInt8(truncatingIfNeeded: dx), UInt8(truncatingIfNeeded: dy))
                if let why = try t.advance(0.02, k) { return try t.place(why) }
            }
            (k.mouseX, k.mouseY) = (0, 0)
            if let why = try t.advance(double(a["seconds"]) ?? 0.1, k) { return try t.place(why) }
            return try t.place(try t.run(0.04, keys: []))
        },
        Tool(name: "read_screen", about: "The text on the screen, worked out from the shapes of the machine's own characters.") { t, _ in textResult(try t.machine.use { $0.screenText.trimmingCharacters(in: .newlines) }) },
        Tool(name: "screenshot", about: "The picture on the television now.", properties: ["path": text("Also save it here, as a PNG")]) { t, a in
            let p = try t.machine.use { $0.picture() }
            guard let png = p.television?.png else { return errorResult("There’s no picture.") }
            if let to = a["path"] as? String { try png.write(to: URL(fileURLWithPath: to)) }
            return imageResult(png, "Frame \(p.number)")
        },
        Tool(name: "start_recording", about: "Start making a movie of the screen, with its sound: in the app only. Time in it is the computer's own, so it plays at the right speed.",
             properties: ["path": text("Where to put it: an .mp4 or a .mov")], required: ["path"]) { t, a in
            guard let r = t.machine as? AgentRecorder else { throw SinclairError("Movies are made by the MacSpectrum app: use macspectrum-mcp --attach.") }
            let u = URL(fileURLWithPath: a["path"] as? String ?? "")
            try r.startRecording(to: u)
            return textResult("Recording to \(u.path).")
        },
        Tool(name: "stop_recording", about: "Finish the movie.") { t, _ in
            guard let u = try (t.machine as? AgentRecorder)?.stopRecording() else { throw SinclairError("Nothing’s being recorded.") }
            return textResult("The movie’s in \(u.path).")
        },
        passes("tape", "Work the tape deck, or see what's on the tape. To SAVE to a new one: record, then type the SAVE and run, then finish. The QL has no tapes.",
               ["do": choice("What to do", ["play", "stop", "rewind", "seek", "eject", "record", "finish"]), "seconds": number("Where to seek to"), "path": text("For finish: a TZX file to keep it in")]),
        passes("disc", "What's in a disc drive or Microdrive, or do something with it: copy files out or in, or start a blank one. Which drives there are depends on the model and what's fitted.",
               ["drive": number("0 is the first, 1 the second…: disc drives, then the Interface 1's Microdrives"), "do": choice("What to do (nothing: say what's in it)", ["eject", "blank", "protect", "save", "add", "extract", "delete", "rename"]),
                "name": text("For extract, delete and rename: the file on the disc or cartridge. For add: what to call it"),
                "path": text("On this computer. For save: where to keep the whole disc or cartridge. For add: what to put on it (a .bas becomes a program, a tape each thing that's on it, anything else code). For extract: where to put it (a name ending .bas gets a program as text, or .tap a tape)"),
                "to": text("For rename: its new name"), "title": text("For blank: a cartridge's name"), "on": flag("For protect: write-protected or not (true)"),
                "address": number("For add: where code loads (32768)"), "line": number("For add: the line a program starts itself from")]),
        Tool(name: "printer_output", about: "What the computer has printed: characters, and a ZX Printer's (or Alphacom's, or Timex's) paper as a picture. BASIC prints with LPRINT, LLIST and COPY.",
             properties: ["since": number("Only what came after this: the `total` from an earlier call")]) { t, a in
            var r = try t.command("printer", a) as? [String: Any] ?? [:]
            let dots = bytes(r.removeValue(forKey: "dots"))
            r["hex"] = nil
            var out = pretty(r)
            if let png = paper(dots), let l = out["content"] as? [Any] {
                out["content"] = [["type": "image", "data": png.base64EncodedString(), "mimeType": "image/png"]] + l
            }
            return out
        },
        passes("machine", "Which model it is, and what's fitted."),
        passes("options_fitted", "The add-ons this model can have (joystick and disc interfaces, sound boxes, memory, ROMs…) with their ids, choices, and what's fitted now."),
        Tool(name: "set_machine", about: "Change to another model, or change what's fitted to it, by the ids and choices options_fitted gives. Some changes restart it. With {\"button\": true} among the options, a Multiface's or disc interface's button is pressed.",
             properties: ["model": choice("Which computer", modelIDs), "options": ["type": "object", "description": "Add-ons by id: true or false for a switch, a choice's id, or a ROM's path. Such as {\"joystick\": \"kempston\", \"if1\": true}"]]) { t, a in
            if let m = a["model"] as? String, try t.machine.use({ $0.model.id }) != m { try t.machine.setModel(m) }
            var o = a["options"] as? [String: Any] ?? [:]
            for (k, v) in a where k != "model" && k != "options" { o[k] = v }
            return pretty(try t.command(o.isEmpty ? "machine" : "set_machine", o))
        },
        passes("keep", "Take an instant snapshot of the whole computer, under a name.", ["name": text("What to call it")]),
        Tool(name: "restore", about: "Go back to a kept snapshot, exactly.", properties: ["name": text("Which")]) { t, a in
            _ = try t.command("restore", a); return try t.place(["text": "Restored."])
        },
        passes("snapshots", "The snapshots that have been kept."),
        Tool(name: "save_state", about: "Save the computer, exactly as it is, to a file only MacSpectrum reads.", properties: ["path": text("Where")], required: ["path"]) { t, a in
            try t.machine.use { $0.saveState() }.write(to: URL(fileURLWithPath: a["path"] as? String ?? ""))
            return textResult("Saved.")
        },
        Tool(name: "load_state", about: "Load a saved state from a file.", properties: ["path": text("Which")], required: ["path"]) { t, a in
            let d = try Data(contentsOf: URL(fileURLWithPath: a["path"] as? String ?? ""))
            try t.machine.use { try $0.loadState(d) }
            return try t.place(["text": "Loaded."])
        },
        Tool(name: "save_snapshot", about: "Save a snapshot other emulators read, in the format its name ends with: sna, z80 or szx for a Spectrum (or scr, only its screen), p for a ZX81, o for a ZX80. They keep less than save_state does.",
             properties: ["path": text("Where")], required: ["path"]) { t, a in
            _ = try t.command("save_snapshot", a); return textResult("Saved.")
        },
        passes("options", "How the emulator behaves.", ["tapeSound": flag("Hear the tape"), "fastLoad": flag("Load tapes at once where the ROM's loader is used"), "fastDisc": flag("Discs don't wait"), "autoplay": flag("The tape plays when a program listens for it"), "stereo": flag("Stereo sound"),
                                                       "mutedChannels": number("A mask of sound channels to silence"), "rewind": flag("Remember the last minute, for going back")]),
        Tool(name: "pause", about: "Hold the computer still (in the app).") { t, _ in try t.machine.setRunning(false); return try t.place(["text": "Paused."]) },
        Tool(name: "set_real_time", about: "Whether the computer in the app runs by itself between tool calls, as it does to begin with, so people can watch and play. Off, it only moves during them, which makes experiments exact: restore then press_keys goes the same way every time. It's let go when you disconnect. Without a window it only ever runs during calls.",
             properties: ["on": flag("Run between calls")], required: ["on"]) { t, a in
            let on = a["on"] as? Bool ?? true
            if t.machine is HeadlessMachine { return textResult("This computer has no window, so it only runs during tool calls anyway.") }
            try t.machine.setRunning(on)
            t.held = !on
            return textResult(on ? "It runs by itself between calls." : "It’s held still between calls.")
        },
        Tool(name: "continue", about: "Carry on after a breakpoint. In the app it then runs by itself (unless set_real_time is off); without a window, for up to `seconds`.",
             properties: ["seconds": number("How long to wait for the next breakpoint (5)")]) { t, a in
            if t.machine.isRunning { try t.machine.setRunning(false) }
            if let why = try t.run(double(a["seconds"]) ?? 5) { return try t.place(why) }
            if !t.basic.points.isEmpty, !(t.machine is HeadlessMachine) {
                // (The core would stop at every one of them.)
                try t.machine.setRunning(false)
                return try t.place(["text": "Nothing stopped it. It’s held here, as conditions and logs in BASIC only work during calls: continue again to go on."])
            }
            if !t.held { try? t.machine.setRunning(true) }
            return try t.place(["text": "Nothing stopped it."])
        },
        Tool(name: "step", about: "Step the CPU: into (one instruction, or `count`), over calls, out of the subroutine, by line of assembler source, to the next frame, scanline or interrupt. (basic_step steps BASIC.)",
             properties: ["kind": choice("What to step (into)", ["into", "over", "out", "line", "line_over", "frame", "scanline", "interrupt", "basic", "basic_over", "basic_out"]),
                          "count": number("How many (1)"), "line": number("The scanline to stop at"), "timeout": number("Emulated seconds to wait (10)")]) { t, a in try t.step(a) },
        Tool(name: "run_to", about: "Run until the program reaches an address.",
             properties: ["address": address("Where to stop."), "timeout": number("Emulated seconds to wait (10)")], required: ["address"]) { t, a in
            var a = a; a["kind"] = "to"; return try t.step(a)
        },
        Tool(name: "measure_cycles", about: "A stopwatch: runs to one address, then on to another, and gives the CPU clocks between (from starting the instruction at the first to starting the one at the second, interrupts and all). They can be the same, for once round a loop. It's left stopped at the second.",
             properties: ["start": address("Where to start the clock."), "end": address("Where to stop it."), "repeat": number("How many times (1, up to 1000), for the least, average and most"), "timeout": number("Emulated seconds to wait for each (10)")],
             required: ["start", "end"]) { t, a in
            func at(_ k: String) throws -> Int { ((try t.command("evaluate", ["expression": "\(a[k] ?? 0)"]) as? [String: Any])?["value"] as? NSNumber)?.intValue ?? 0 }
            let (start, end) = (try at("start"), try at("end"))
            func now() throws -> (pc: Int, at: UInt64) { try t.machine.use { ($0.object("status")["pc"] as? Int ?? 0, $0.now) } }
            var wrong: [String: Any]?
            func reach(_ to: Int) throws -> Bool {
                let why = try t.go(["kind": "to", "address": to, "timeout": double(a["timeout"]) ?? 10])
                // (Something else might have stopped it.)
                if why?["kind"] as? String == "step" { return true }
                wrong = ["text": (why?["text"] as? String).map { $0 + ", before it got to \(hex(to))." } ?? "It hasn’t got to \(hex(to)) yet."]
                return false
            }
            var times: [UInt64] = []
            for _ in 0..<min(max(Int(double(a["repeat"]) ?? 1), 1), 1000) {
                if try now().pc != start, try !reach(start) { break }
                let from = try now().at
                if try !reach(end) { break }
                times.append(try now().at - from)
            }
            guard !times.isEmpty else { return try t.place(wrong) }
            let hz = try t.machine.use { $0.hz }
            let say = { (n: Double) in "\(n == n.rounded() ? String(Int(n)) : String(format: "%.1f", n)) cycles (\(String(format: "%.2f", n / hz * 1e6)) µs)" }
            let average = Double(times.reduce(0, +)) / Double(times.count)
            let s = times.count == 1 ? say(average) : "\(times.count) times: least \(say(Double(times.min()!))), average \(say(average)), most \(say(Double(times.max()!)))"
            return textResult(s + ((wrong?["text"] as? String).map { "\n" + $0 } ?? ""))
        },
        Tool(name: "step_back", about: "Undo instructions: the computer goes back in time.", properties: ["count": number("How many (1)")]) { t, a in
            _ = try t.command("back", a); return try t.place(nil)
        },
        Tool(name: "reverse_continue", about: "Run backwards to the last time a breakpoint or watchpoint would have stopped it: who wrote this value?") { t, _ in
            let r = try t.command("reverse_continue") as? [String: Any]
            return try t.place(r?["reason"] as? [String: Any])
        },
        Tool(name: "rewind", about: "Go back some seconds (up to about a minute).", properties: ["seconds": number("How far (1)")]) { t, a in
            _ = try t.command("rewind", a); return try t.place(nil)
        },
        Tool(name: "registers", about: "The CPU's registers: the Z80's, or the QL's 68008's (d0 to d7, a0 to a7, sr).") { t, _ in textResult(registers(try t.command("registers") as? [String: Any] ?? [:])) },
        passes("set_register", "Change a register.", ["name": text("Such as a, hl, ix or pc; on the QL d0, a6 or sr"), "value": address("Its new value.")], required: ["name", "value"]),
        Tool(name: "read_memory", about: "Memory, as hex and text.", properties: ["address": address("Where."), "length": number("How many bytes (128)")], required: ["address"]) { t, a in
            var a = a; a["length"] = min((a["length"] as? NSNumber)?.intValue ?? 128, 16384)
            let r = try t.command("peek", a) as? [String: Any] ?? [:]
            let at = UInt32(truncatingIfNeeded: (r["address"] as? NSNumber)?.int64Value ?? 0), bytes = bytes(r["hex"])
            return textResult(stride(from: 0, to: bytes.count, by: 16).map { i in
                let row = bytes[i..<min(i + 16, bytes.count)]
                let h = row.map { String(format: "%02X", $0) }.joined(separator: " ").padding(toLength: 47, withPad: " ", startingAt: 0)
                return String(format: "%04X  ", at &+ UInt32(i)) + h + "  " + String(row.map { (32..<127).contains($0) ? Character(UnicodeScalar($0)) : "." })
            }.joined(separator: "\n"))
        },
        passes("write_memory", "Change memory: hex bytes, text (as ASCII), or a value of 1, 2 or 4 bytes, in the CPU's own order.",
               ["address": address("Where."), "hex": text("Bytes, such as \"0A 00\""), "text": text("Text"), "value": address("A number."), "size": number("Its size: 1, 2 or 4 bytes")],
               required: ["address"], command: "poke"),
        passes("search_memory", "Find bytes, text or a value in RAM, paged in or not. Give an earlier search's addresses as `within` to narrow it down as the value changes.",
               ["hex": text("Bytes"), "text": text("Text, as ASCII (which the ZX80 and ZX81 don't use)"), "value": address("A number."), "size": number("1, 2 or 4 bytes"),
                "within": ["type": "array", "items": ["type": "integer"], "description": "Addresses to look at again"], "max": number("How many to list (100)")], command: "search"),
        passes("regions", "The memory there is, by address: what the CPU sees, then everything that can be paged in. read_memory and write_memory take any of these addresses."),
        Tool(name: "disassemble", about: "The code at an address (or where the program is).",
             properties: ["address": address("Where (PC)."), "count": number("Instructions (24)"), "before": number("Instructions before it to show too")]) { t, a in
            var a = a; if a["count"] == nil { a["count"] = 24 }
            let l = try t.command("disassemble", a) as? [[String: Any]] ?? []
            let wide = l.map { ($0["hex"] as? String ?? "").count }.max() ?? 8
            return textResult(l.map { d in
                let head = (d["symbol"] as? String).map { "\($0):\n" } ?? ""
                let mark = d["current"] as? Bool == true ? "→" : d["breakpoint"] != nil ? "●" : " "
                let note = (d["note"] as? String).map { "   ; \($0)" } ?? ""
                return "\(head)\(mark) \(hex(d["address"]).dropFirst())  \((d["hex"] as? String ?? "").padding(toLength: max(8, wide), withPad: " ", startingAt: 0))  \(d["text"] ?? "")\(note)"
            }.joined(separator: "\n"))
        },
        passes("assemble", "Assemble Z80 code at an address, and with write put it in memory. (For whole programs, use open with an .asm file. There's no assembler for the QL.)",
               ["address": address("Where it goes."), "source": text("One instruction, label or directive to a line"), "write": flag("Put it in memory")], required: ["address", "source"]),
        passes("add_breakpoint", "Stop when code runs (execute), memory is read or written (read, write, access), a port is used (in, out), there's an interrupt, BASIC gets to a line, or BASIC's about to report an error.",
               ["kind": choice("What sort (execute)", ["execute", "read", "write", "access", "in", "out", "interrupt", "basic", "basic_error"]),
                "address": address("Where; for ports, the port."), "length": address("Bytes to watch (1); for ports, which bits of the address matter, such as $FF."),
                "file": text("Or a source file…"), "line": number("…and line; or for basic, the line's number"),
                "condition": text("Only when this is true, such as a == 5 && [hl + 1] > 100. (For conditions in BASIC, use basic_set_breakpoint)"), "log": text("Don't stop: log this, with {expressions}"),
                "ignore": number("Let it pass this many times first")]),
        passes("breakpoints", "The breakpoints, and how often each has been met."),
        passes("update_breakpoint", "Change a breakpoint.", ["id": number("Which"), "enabled": flag("On or off"), "condition": text("A condition"), "log": text("Text to log"), "ignore": number("Times to ignore")], required: ["id"]),
        Tool(name: "delete_breakpoint", about: "Delete a breakpoint, or all of them.", properties: ["id": number("Which"), "all": flag("All of them")]) { t, a in
            let r = try t.command("delete_breakpoint", a)
            t.basic.forget((a["id"] as? NSNumber)?.intValue)
            return pretty(r)
        },
        passes("call_stack", "Who called whom to get here."),
        passes("evaluate", "Work out an expression: registers, symbols, [a byte], w[a word], and C's operators. (basic_evaluate has BASIC's.)", ["expression": text("Such as w[ix + 2] & $3FFF")], required: ["expression"]),
        passes("hardware", "The state of the chips and of everything plugged in: what there is depends on the model."),
        passes("trace", "Record every instruction. Turn it on, run, then read the last of them with the values they made.", ["on": flag("Start or stop"), "count": number("How many to list (100)")]),
        passes("profile", "Find where the time goes, by function. Turn it on, run, then read it.", ["on": flag("Start or stop"), "clear": flag("Start again from nothing"), "max": number("How many functions (40)")]),
        Tool(name: "debug_log", about: "What log points have written: the debugger's, then basic_set_breakpoint's.", properties: ["since": number("Only the debugger's lines after this number")]) { t, a in
            var r = try t.command("log", a) as? [String: Any] ?? [:]
            if !t.basic.log.isEmpty { r["basic"] = t.basic.log.suffix(1000).map(\.text) }
            return pretty(r)
        },
        passes("load_symbols", "Names for addresses, from sjasmplus, Pasmo, RASM, WinAPE or VICE, or lines of \"name equ address\".",
               ["path": text("The file"), "replace": flag("Forget the others")], required: ["path"]),
        passes("find_symbols", "Look symbols up by name, the ROM's among them.", ["text": text("Part of the name"), "max": number("How many (100)")]),
        passes("add_symbol", "Name an address.", ["name": text("Its name"), "address": address("Where.")], required: ["name", "address"]),
    ]
}

/// Paths made whole, as whoever opens them may be somewhere else.
func absolutePaths(_ tool: String, _ a: [String: Any]) -> [String: Any] {
    func whole(_ p: String) -> String {
        let e = (p as NSString).expandingTildeInPath
        return e.hasPrefix("/") || e.isEmpty ? e : (FileManager.default.currentDirectoryPath as NSString).appendingPathComponent(e)
    }
    var a = a
    if let p = a["path"] as? String { a["path"] = whole(p) }
    if tool == "set_machine" {
        // (Some add-ons are a file, such as a ROM. The rest aren't one that's here.)
        func files(_ d: [String: Any]) -> [String: Any] {
            d.mapValues { v in
                if let d = v as? [String: Any] { return files(d) }
                guard let p = v as? String, p.contains(where: { "./".contains($0) }), FileManager.default.fileExists(atPath: whole(p)) else { return v }
                return whole(p)
            }
        }
        a = files(a)
    }
    return a
}
