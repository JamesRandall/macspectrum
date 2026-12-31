import Foundation
#if canImport(Glibc)
import Glibc
#endif
import SinclairKit

/// The Debug Adapter Protocol, over stdio or a socket, so VS Code (and others) can debug
/// Z80 programs (source lines, or disassembly), BASIC ones by line and statement, and the QL's 68008 by disassembly.
public final class DAPServer: @unchecked Sendable {
    let machine: AgentMachine
    private let input: FileHandle, to: FileHandle
    private let output = NSLock()
    private var sequence = 0
    private let work = DispatchQueue(label: "macspectrum.dap")
    private var running = false
    private var stopOnEntry = false
    /// It's source, and so stops where it starts by itself.
    private var stopsItself = false
    /// Stop as soon as it’s attached.
    private var attached = false
    private var buffer = Data()
    /// It's stopped in a BASIC program, so stepping and expressions are BASIC's.
    private var inBasic = false
    private var stepping = false
    private var basicFiles: [String: BasicFile] = [:]
    private let basic = BasicPoints()
    /// Why it last stopped, for "exceptionInfo".
    private var error: String?
    /// Breakpoint ids by where they came from, to replace them when it changes.
    private var bySource: [String: [Int]] = [:]
    private var printed = 0, logged = 0, basicLogged = 0
    private var program: String?
    private var model: String?
    private var options: Object = [:]

    public init(machine: AgentMachine, input: FileHandle = .standardInput, output: FileHandle = .standardOutput) {
        self.machine = machine
        self.input = input
        to = output
    }

    typealias Object = [String: Any]

    // MARK: Messages

    private func send(_ m: Object) {
        output.lock(); defer { output.unlock() }
        sequence += 1
        var m = m
        m["seq"] = sequence
        guard let d = try? JSONSerialization.data(withJSONObject: m) else { return }
        try? to.write(contentsOf: Data("Content-Length: \(d.count)\r\n\r\n".utf8) + d)
    }
    private func event(_ name: String, _ body: Object = [:]) { send(["type": "event", "event": name, "body": body]) }

    private func read() -> Object? {
        while true {
            if let end = buffer.range(of: Data("\r\n\r\n".utf8)) {
                let head = String(decoding: buffer[buffer.startIndex..<end.lowerBound], as: UTF8.self)
                let n = head.split(separator: "\r\n").compactMap { l -> Int? in
                    let p = l.split(separator: ":", maxSplits: 1)
                    return p.count == 2 && p[0].lowercased() == "content-length" ? Int(p[1].trimmingCharacters(in: .whitespaces)) : nil
                }.first ?? 0
                if buffer.distance(from: end.upperBound, to: buffer.endIndex) >= n {
                    let stop = buffer.index(end.upperBound, offsetBy: n)
                    let body = buffer[end.upperBound..<stop]
                    let m = try? JSONSerialization.jsonObject(with: body) as? Object
                    buffer = Data(buffer[stop...])
                    return m ?? [:]
                }
            }
            var chunk = [UInt8](repeating: 0, count: 65536)
            #if canImport(Darwin)
            let n = Darwin.read(input.fileDescriptor, &chunk, chunk.count)
            #else
            let n = Glibc.read(input.fileDescriptor, &chunk, chunk.count)
            #endif
            guard n > 0 else { return nil }
            buffer.append(contentsOf: chunk[0..<n])
        }
    }

    public func run() {
        while let m = read() {
            guard m["type"] as? String == "request", let c = m["command"] as? String else { continue }
            let a = m["arguments"] as? Object ?? [:]
            var reply: Object = ["type": "response", "request_seq": m["seq"] ?? 0, "command": c]
            // Whatever it's doing gives way: the computer answers between slices.
            let wasRunning = running
            if running { halt() }
            do {
                reply["success"] = true
                reply["body"] = try handle(c, a)
            } catch {
                reply["success"] = false
                reply["message"] = error.localizedDescription
            }
            send(reply)
            if c == "initialize" { event("initialized") }
            if c == "disconnect" || c == "terminate" { break }
            after(c, wasRunning: wasRunning)
        }
        halt()
        // An app's computer goes on without us.
        for id in bySource.values.joined() { _ = try? command("delete_breakpoint", ["id": id]) }
        try? machine.setRunning(true)
    }

    private func halt() {
        running = false
        machine.interrupt()
        work.sync {}
    }

    /// What a request sets going, once it's been answered.
    private func after(_ c: String, wasRunning: Bool) {
        switch c {
        case "configurationDone":
            if attached { stopped("entry", nil) } else if stopOnEntry { goToEntry() } else { go() }
        case "continue", "next", "stepIn", "stepOut": go()
        case "pause": if wasRunning { stopped("pause", nil) }
        case "stepBack", "reverseContinue", "restart": if c == "restart" { go() } else { stopped("step", nil) }
        default: if wasRunning { go() }
        }
    }

    private func goToEntry() {
        work.async { [self] in
            running = true
            // BASIC stops at its first line, once it's been loaded and RUN.
            var first: Int?
            if let program, Self.isBasic(program), let line = basicFile(program).numbers.first {
                first = (try? command("add_breakpoint", ["kind": "basic", "line": line]) as? Object)?["id"] as? Int
            }
            if stopsItself || first != nil {
                let why = try? runOn()
                if let first { _ = try? command("delete_breakpoint", ["id": first]) }
                guard running else { return }
                running = false
                inBasic = first != nil
                return stopped("entry", why)
            }
            running = false
            stopped("entry", nil)
        }
    }

    private func go() {
        running = true
        work.async { [self] in
            // (A step ends at the first stop there is, so ones that BASIC's conditions would let by are held back.)
            let why = try? stepping ? basic.without(machine) { try runOn() } : runOn()
            stepping = false
            prints()
            guard running else { return }
            running = false
            // (With no reason, someone paused it in the app.)
            guard let why else { return stopped("pause", nil) }
            let id = why["breakpoint"] as? Int
            if bySource["*errors"]?.contains(id ?? -1) == true { return stopped("exception", why) }
            // A step in BASIC stays in BASIC; stopping at anything of the CPU's is a stop there.
            if let id { inBasic = bySource.contains { Self.isBasic($0.key) && $0.value.contains(id) } }
            stopped(why["kind"] as? String == "step" ? "step" : "breakpoint", why)
        }
    }
    /// Until something stops it that should.
    private func runOn() throws -> Object? {
        while let why = try machine.runOn(while: { [self] in self.prints(); return self.running }) {
            if try !basic.passes(why, machine) { return why }
        }
        return nil
    }

    private func prints() {
        guard let (t, l) = try? machine.use({ [printed, logged] s in (s.object("printer", ["since": printed]), s.object("log", ["since": logged])) }) else { return }
        printed = t["total"] as? Int ?? printed
        logged = l["last"] as? Int ?? logged
        if let s = t["text"] as? String, !s.isEmpty { event("output", ["category": "stdout", "output": s]) }
        var lines = (l["lines"] as? [Object] ?? []).map { $0["text"] as? String ?? "" }
        for x in basic.log where x.number > basicLogged { lines.append(x.text); basicLogged = x.number }
        for line in lines { event("output", ["category": "console", "output": line + "\n"]) }
    }

    private func stopped(_ reason: String, _ why: Object?) {
        var b: Object = ["reason": reason, "threadId": 1, "allThreadsStopped": true]
        error = reason == "exception" ? why?["text"] as? String : nil
        // Paused, or its program broken: BASIC if that's what's being debugged.
        if reason == "exception" || reason == "pause" || attached && reason == "entry" { inBasic = (!basicFiles.isEmpty || program.map(Self.isBasic) == true) && basicLine > 0 }
        if inBasic, basicLine == 0 { inBasic = false }
        if let t = why?["text"] as? String { b["text"] = t; b["description"] = t }
        if let i = why?["breakpoint"] as? Int { b["hitBreakpointIds"] = [i] }
        event("stopped", b)
    }

    // MARK: Requests

    private func command(_ n: String, _ a: Object = [:]) throws -> Any { try machine.use { try $0.command(n, a) } }
    private func hex(_ v: Any?) -> String { SinclairTools.hex(v) }
    /// An address for the editor to give back: the protocol has them so.
    private func reference(_ v: Any?) -> String { "0x" + hex(v).dropFirst() }
    private var basicLine: Int { (try? machine.use { $0.object("status")["basicLine"] as? Int }) ?? 0 }

    // MARK: BASIC's source

    /// A listing in a file: which of its lines has which of BASIC's.
    private struct BasicFile {
        /// By line of the file, from 1: the number it has, or that the next one has.
        var at: [Int] = [0]
        var lines: [Int: Int] = [:]
        var numbers: [Int] = []
        init(_ text: String) {
            let l = text.split(separator: "\n", omittingEmptySubsequences: false)
            for (i, t) in l.enumerated() {
                let n = Int(t.drop { $0 == " " || $0 == "\t" }.prefix { $0.isASCII && $0.isNumber }) ?? 0
                at.append(n)
                if n > 0 { lines[n] = i + 1; numbers.append(n) }
            }
            numbers.sort()
        }
        func number(near line: Int) -> Int? { line > 0 && line < at.count ? at[line...].first { $0 > 0 } : nil }
    }
    static func isBasic(_ path: String) -> Bool { (path as NSString).pathExtension.lowercased() == "bas" }
    private func basicFile(_ path: String) -> BasicFile {
        if let f = basicFiles[path] { return f }
        let f = BasicFile((try? Data(contentsOf: URL(fileURLWithPath: path))).map { String(decoding: $0, as: UTF8.self) } ?? "")
        basicFiles[path] = f
        return f
    }
    /// The file a line of the program's in, and where.
    private func basicSource(_ line: Int) -> (path: String, line: Int)? {
        let l = [program].compactMap { $0 }.filter(Self.isBasic) + basicFiles.keys.sorted()
        for p in l { if let n = basicFile(p).lines[line] { return (p, n) } }
        return nil
    }

    private func handle(_ c: String, _ a: Object) throws -> Object {
        switch c {
        case "initialize":
            return ["supportsConfigurationDoneRequest": true, "supportsConditionalBreakpoints": true, "supportsHitConditionalBreakpoints": true,
                    "supportsLogPoints": true, "supportsStepBack": true, "supportsSetVariable": true, "supportsReadMemoryRequest": true,
                    "supportsWriteMemoryRequest": true, "supportsDisassembleRequest": true, "supportsInstructionBreakpoints": true,
                    "supportsSteppingGranularity": true, "supportsEvaluateForHovers": true, "supportsRestartRequest": true, "supportsFunctionBreakpoints": true,
                    "supportsDataBreakpoints": true, "supportsTerminateRequest": true, "supportsExceptionInfoRequest": true,
                    "exceptionBreakpointFilters": [["filter": "errors", "label": "BASIC errors", "default": true, "description": "Stop where a BASIC program goes wrong, before it says so"],
                                                   ["filter": "interrupts", "label": "Interrupts", "default": false]]]
        case "launch":
            guard let p = a["program"] as? String else { throw SinclairError("The launch configuration needs a “program”: an .asm or .bas file, or a tape, disc, cartridge or snapshot.") }
            program = p
            stopOnEntry = a["stopOnEntry"] as? Bool ?? false
            model = a["model"] as? String
            options = a["options"] as? Object ?? [:]
            try open()
            if let d = a["disc"] as? String { _ = try machine.open(d, ["start": false]) }
            if let s = a["symbols"] as? String { _ = try command("load_symbols", ["path": s]) }
            return [:]
        case "attach":
            try machine.setRunning(false)
            if let s = a["symbols"] as? String { _ = try command("load_symbols", ["path": s]) }
            attached = a["stopOnEntry"] as? Bool ?? false
            return [:]
        case "restart":
            try machine.setRunning(false)
            if program != nil { try open() } else { _ = try command("power_cycle") }
            printed = 0
            return [:]
        case "configurationDone", "disconnect", "terminate", "pause": return [:]
        case "setBreakpoints":
            let source = a["source"] as? Object ?? [:]
            let file = source["path"] as? String ?? source["name"] as? String ?? ""
            if Self.isBasic(file) {
                basicFiles[file] = nil // (It may have been edited.)
                return ["breakpoints": try replace(file, a["breakpoints"] as? [Object] ?? [])]
            }
            return ["breakpoints": try replace(file, (a["breakpoints"] as? [Object] ?? []).map { $0.merging(["file": file]) { x, _ in x } })]
        case "setInstructionBreakpoints":
            return ["breakpoints": try replace("*instructions", (a["breakpoints"] as? [Object] ?? []).map { b in
                var b = b
                b["address"] = "(\(b["instructionReference"] as? String ?? "0")) + \(b["offset"] as? Int ?? 0)"
                return b
            })]
        case "setFunctionBreakpoints":
            return ["breakpoints": try replace("*functions", (a["breakpoints"] as? [Object] ?? []).map { $0.merging(["address": $0["name"] ?? ""]) { x, _ in x } })]
        case "dataBreakpointInfo":
            let name = a["name"] as? String ?? ""
            guard let v = try? command("evaluate", ["expression": name]) as? Object else { return ["dataId": NSNull(), "description": "\(name) isn’t in memory."] }
            return ["dataId": reference(v["value"]), "description": "\(name) (\(hex(v["value"])))", "accessTypes": ["read", "write", "readWrite"]]
        case "setDataBreakpoints":
            return ["breakpoints": try replace("*data", (a["breakpoints"] as? [Object] ?? []).map { b in
                var b = b
                b["address"] = b["dataId"]
                b["kind"] = ["read": "read", "readWrite": "access"][b["accessType"] as? String ?? ""] ?? "write"
                return b
            })]
        case "setExceptionBreakpoints":
            let on = a["filters"] as? [String] ?? []
            return ["breakpoints": try replace("*errors", on.contains("errors") ? [["kind": "basic_error"]] : []) + replace("*interrupts", on.contains("interrupts") ? [["kind": "interrupt"]] : [])]
        case "exceptionInfo": return ["exceptionId": "BASIC error", "description": error ?? "", "breakMode": "always"]
        case "threads": return ["threads": [["id": 1, "name": try machine.use { $0.model.family } == .ql ? "68008" : "Z80"]]]
        case "stackTrace":
            let l = try command("call_stack") as? [Object] ?? []
            var frames: [Object] = []
            if inBasic {
                let line = basicLine
                var o: Object = ["id": 1000, "name": "Line \(line)", "line": 0, "column": 0]
                if let s = basicSource(line) {
                    o["source"] = ["name": (s.path as NSString).lastPathComponent, "path": s.path]
                    (o["line"], o["column"]) = (s.line, 1)
                }
                frames.append(o)
            }
            frames += l.enumerated().map { i, f -> Object in
                var o: Object = ["id": i + 1, "name": f["name"] as? String ?? hex(f["pc"]), "line": 0, "column": 0, "instructionPointerReference": reference(f["pc"])]
                if let file = f["file"] as? String, let line = f["line"] as? Int {
                    o["source"] = ["name": (file as NSString).lastPathComponent, "path": file]
                    o["line"] = line
                }
                return o
            }
            return ["stackFrames": frames, "totalFrames": frames.count]
        case "scopes":
            let basic: Object = ["name": "BASIC variables", "variablesReference": 3, "expensive": false]
            let ours: [Object] = [["name": "Registers", "variablesReference": 1, "expensive": false, "presentationHint": "registers"],
                                  ["name": "Other registers", "variablesReference": 2, "expensive": false]]
            return ["scopes": inBasic ? [basic] + ours : ours + [basic]]
        case "variables":
            if a["variablesReference"] as? Int == 3 {
                return ["variables": (try command("variables") as? [Object] ?? []).map { ["name": $0["name"] ?? "", "value": "\($0["value"] ?? "")", "variablesReference": 0, "memoryReference": reference($0["address"])] }]
            }
            let r = try command("registers") as? Object ?? [:], first = a["variablesReference"] as? Int == 1
            let names = r["d0"] != nil ? (first ? ["pc", "sr"] + (0..<8).map { "d\($0)" } + (0..<8).map { "a\($0)" } : ["usp", "ssp"])
                : first ? ["pc", "sp", "af", "bc", "de", "hl", "ix", "iy"] : ["af'", "bc'", "de'", "hl'", "i", "r"]
            return ["variables": names.filter { r[$0] is NSNumber }.map { ["name": $0, "value": hex(r[$0]), "variablesReference": 0, "memoryReference": reference(r[$0])] }]
        case "setVariable":
            let v = try command("set_register", ["name": a["name"] ?? "", "value": a["value"] ?? "0"]) as? Object
            return ["value": hex(v?["value"])]
        case "evaluate":
            let e = a["expression"] as? String ?? ""
            if inBasic, let v = try? machine.use({ try BasicExpression.evaluate(e, BasicVariables($0)) }) { return ["result": v.description, "variablesReference": 0] }
            let v = try command("evaluate", ["expression": e]) as? Object ?? [:]
            var s = "\(hex(v["value"])) (\(v["signed"] ?? 0))"
            if let n = v["symbol"] as? String { s += " \(n)" }
            return ["result": s, "variablesReference": 0, "memoryReference": reference(v["value"])]
        case "continue": return ["allThreadsContinued": true]
        case "next", "stepIn", "stepOut":
            let byLine = a["granularity"] as? String != "instruction"
            stepping = true
            if inBasic, byLine {
                // (From the main program, there's nowhere to step out to but its end.)
                if (try? command("step", ["kind": ["next": "basic_over", "stepIn": "basic"][c] ?? "basic_out"])) == nil, c != "stepOut" { throw SinclairError("BASIC isn’t running a program.") }
                return [:]
            }
            inBasic = false
            let kind = c == "stepOut" ? "out" : c == "next" ? (byLine ? "line_over" : "over") : (byLine ? "line" : "into")
            _ = try command("step", ["kind": kind])
            return [:]
        case "stepBack": _ = try command("back"); return [:]
        case "reverseContinue": _ = try command("reverse_continue"); return [:]
        case "readMemory":
            let at = "(\(a["memoryReference"] as? String ?? "0")) + \(a["offset"] as? Int ?? 0)"
            let r = try command("peek", ["address": at, "length": a["count"] ?? 0]) as? Object ?? [:]
            let h = Array((r["hex"] as? String ?? "").utf8)
            let d = Data(stride(from: 0, to: h.count, by: 2).compactMap { UInt8(String(decoding: h[$0..<$0 + 2], as: UTF8.self), radix: 16) })
            return ["address": reference(r["address"]), "data": d.base64EncodedString()]
        case "writeMemory":
            let d = Data(base64Encoded: a["data"] as? String ?? "") ?? Data()
            _ = try command("poke", ["address": "(\(a["memoryReference"] as? String ?? "0")) + \(a["offset"] as? Int ?? 0)", "hex": d.map { String(format: "%02X", $0) }.joined()])
            return ["bytesWritten": d.count]
        case "disassemble":
            let skip = a["instructionOffset"] as? Int ?? 0, count = a["instructionCount"] as? Int ?? 32
            let at = "(\(a["memoryReference"] as? String ?? "0")) + \(a["offset"] as? Int ?? 0)"
            // (Instructions are of any length, so going back or on is by the disassembler's count.)
            var l = try command("disassemble", ["address": at, "count": count + max(0, skip), "before": max(0, -skip)]) as? [Object] ?? []
            l = Array(l.dropFirst(max(0, skip)).prefix(count))
            return ["instructions": l.map { d -> Object in
                var o: Object = ["address": reference(d["address"]), "instruction": d["text"] ?? "", "instructionBytes": d["hex"] ?? ""]
                if let s = d["symbol"] { o["symbol"] = s }
                if let f = d["file"] as? String, let n = d["line"] as? Int { o["location"] = ["name": (f as NSString).lastPathComponent, "path": f]; o["line"] = n }
                return o
            }]
        default: throw SinclairError("MacSpectrum doesn’t do “\(c)”.")
        }
    }

    /// Starts the program again from nothing.
    private func open() throws {
        guard let program else { return }
        stopsItself = stopOnEntry && ["asm", "z80", "s"].contains((program as NSString).pathExtension.lowercased())
        inBasic = false
        try? machine.setRunning(false)
        if let model, try machine.use({ $0.model.id }) != model { try machine.setModel(model) }
        if !options.isEmpty { _ = try command("set_machine", options) }
        _ = try machine.open(program, ["stopAtStart": stopsItself, "paused": true].merging(model.map { ["model": $0] } ?? [:]) { x, _ in x })
        try? machine.setRunning(false)
        printed = 0
    }

    /// Swaps one source's breakpoints for new ones, saying which could be set.
    private func replace(_ source: String, _ wanted: [Object]) throws -> [Object] {
        for id in bySource[source] ?? [] { _ = try? command("delete_breakpoint", ["id": id]); basic.forget(id) }
        var ids: [Int] = []
        let out = wanted.map { b -> Object in
            var a: Object = [:]
            for k in ["address", "file", "line", "condition", "kind"] { if let v = b[k] { a[k] = v } }
            if let m = b["logMessage"] as? String, !m.isEmpty { a["log"] = m }
            if let n = (b["hitCondition"] as? String).flatMap({ Int($0.filter(\.isNumber)) }) { a["ignore"] = max(0, n - 1) }
            do {
                if Self.isBasic(source) {
                    let file = basicFile(source)
                    guard let n = file.number(near: b["line"] as? Int ?? 0), let line = file.lines[n] else { throw SinclairError("There’s no numbered line there.") }
                    let r = try machine.use { [basic] s in
                        try basic.add(s, line: n, condition: b["condition"] as? String ?? "", log: b["logMessage"] as? String ?? "", ignore: a["ignore"] as? Int ?? 0)
                    }
                    ids.append(r["id"] as? Int ?? 0)
                    return ["id": r["id"] ?? 0, "verified": true, "line": line]
                }
                let r = try command("add_breakpoint", a) as? Object ?? [:]
                let id = r["id"] as? Int ?? 0
                ids.append(id)
                var o: Object = ["id": id, "verified": true]
                if ["execute", "read", "write", "access"].contains(r["kind"] as? String ?? "") { o["instructionReference"] = reference(r["address"]) }
                if b["file"] != nil, let l = r["line"] as? Int { o["line"] = l }
                return o
            } catch { return ["verified": false, "message": error.localizedDescription] }
        }
        bySource[source] = ids
        return out
    }
}
