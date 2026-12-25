import Foundation
import SinclairKit
import Testing
@testable import SinclairAgent
@testable import SinclairPreview

private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
private let programs = root.appendingPathComponent("Tests/programs")

private func tools(_ model: String = "48k") throws -> SinclairTools {
    let t = SinclairTools(machine: try HeadlessMachine(roms: root.appendingPathComponent("resources/roms"), model: model))
    _ = t.call("run_until_idle", ["max": 20])
    return t
}
private func text(_ r: [String: Any]) -> String {
    (r["content"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined(separator: "\n")
}
/// Calls a tool that should work.
@discardableResult
private func ok(_ t: SinclairTools, _ name: String, _ a: [String: Any] = [:], _ at: SourceLocation = #_sourceLocation) -> String {
    let r = t.call(name, a)
    #expect(r["isError"] == nil, "\(name): \(text(r))", sourceLocation: at)
    return text(r)
}

/// Nothing's in it, for what doesn't need a computer.
private final class NoMachine: AgentMachine {
    func use<T>(_ body: @escaping (Sinclair) throws -> T) throws -> T { throw SinclairError("There’s no computer.") }
    func advance(seconds: Double, input: Keys?) throws -> [String: Any]? { nil }
    func setRunning(_ running: Bool) throws {}
    var isRunning: Bool { false }
    func runOn(while going: () -> Bool) throws -> [String: Any]? { nil }
    func interrupt() {}
    func open(_ path: String, _ options: [String: Any]) throws -> Any { NSNull() }
}

@Test func everyToolHasAGoodSchema() throws {
    let l = SinclairTools(machine: NoMachine()).toolList
    #expect(l.count > 60)
    #expect(Set(l.map { $0["name"] as! String }).count == l.count)
    #expect(JSONSerialization.isValidJSONObject(l))
    for t in l {
        let s = t["inputSchema"] as! [String: Any], p = s["properties"] as! [String: Any]
        for r in s["required"] as! [String] { #expect(p[r] != nil, "\(t["name"]!) requires \(r)") }
        for word in ["CPC", "AMSDOS", "Locomotive", "Gate Array", "CRTC", "&C", "&8"] { #expect(!"\(t)".contains(word), "\(t["name"]!) says \(word)") }
    }
    #expect(Model.all.count == 11 && SinclairTools.modelIDs.contains("ql"))
}

@Test func basicExpressions() throws {
    let v = BasicVariables([
        ["name": "score", "value": 7], ["name": "n$", "value": "\"FRED\""], ["name": "a(2,3)", "value": "1, 2, 3, 4, 5, 6"], ["name": "w$(2)", "value": "\"x,y\", \"z\""], ["name": "score", "value": 99],
        ["name": "i", "value": "5 (to 10, step 1, from line 10)", "kind": "loop"], ["name": "b(200)", "value": "1, 2…"],
    ], peek: { $0 & 255 })
    let good: [(String, String)] = [
        ("score+1*2", "9"), ("score > 5 AND n$ = \"FRED\"", "1"), ("SCORE<>7 OR 0", "0"), ("n$(2 TO 3)", "\"RE\""), ("n$(1)", "\"F\""), ("a(2,1)", "4"), ("w$(1)+\"!\"", "\"x,y!\""),
        ("-2^2", "-4"), ("2**3", "8"), ("LEN n$*2", "8"), ("i*2", "10"), ("b(2)", "2"), ("INT (7/2)", "3"), ("CHR$ 65+STR$ 12", "\"A12\""), ("PEEK 16385", "1"), ("NOT score", "0"), ("NOT 0 AND 1", "1"), ("7 MOD 4", "3"), ("\"say \"\"hi\"\"\"", "\"say \"hi\"\""),
        ("SQR 2", "1.41421356"), ("(score-5)*(score+5)", "24"), ("1e3", "1000"), ("n$(2 TO )", "\"RED\""), ("n$(3 TO 2)", "\"\""),
    ]
    for (e, want) in good { #expect(try BasicExpression.evaluate(e, v).description == want, "\(e)") }
    for e in ["", "1+", "(2", "nothing", "\"a", "1/0", "n$+1", "a(3,1)", "a(1)", "b(3)", "n$(9)", "1 2", String(repeating: "(", count: 5000)] {
        #expect(throws: SinclairError.self, "\(e.prefix(20))") { try BasicExpression.evaluate(e, v) }
    }
    #expect(BasicExpression.fill("{score}: {n$} {what} {", v) == "7: FRED {what?} {")
    // (A QL's subscripts start at 0.)
    #expect(try BasicExpression.evaluate("a(1,1)", BasicVariables([["name": "a(1,2)", "value": "1, 2, 3, 4, 5, 6"]], base: 0)).description == "5")
}

@Test func pathsAreMadeWhole() {
    let here = FileManager.default.currentDirectoryPath
    #expect(absolutePaths("open", ["path": "x.tap"])["path"] as? String == here + "/x.tap")
    #expect(absolutePaths("disc", ["to": "b", "path": "/a"])["to"] as? String == "b")
    #expect((absolutePaths("set_machine", ["options": ["joystick": "kempston"]])["options"] as? [String: Any])?["joystick"] as? String == "kempston")
}

@Test func previewsATape() throws {
    // A header and its block: Program "HI <1>".
    func block(_ flag: UInt8, _ d: [UInt8]) -> [UInt8] {
        let b = [flag] + d, sum = b.reduce(0, ^), n = b.count + 1
        return [UInt8(n & 255), UInt8(n >> 8)] + b + [sum]
    }
    let u = FileManager.default.temporaryDirectory.appendingPathComponent("macspectrum-\(UUID().uuidString).tap")
    defer { try? FileManager.default.removeItem(at: u) }
    try Data(block(0, [0] + Array("HI <1>    ".utf8) + [3, 0, 10, 0, 3, 0]) + block(255, [1, 2, 3])).write(to: u)
    let h = FilePreview.html(u)
    #expect(h.contains("HI &lt;1&gt;") && h.contains("Program") && h.contains("Tape"), "\(h.suffix(600))")
    #expect(FilePreview.html(programs.appendingPathComponent("count.bas")).contains("LET score=0"))
    #expect(FilePreview.html(URL(fileURLWithPath: "/nowhere.tap")).contains("<p>"))
}

// MARK: With a computer

@Test func debugsAProgram() throws {
    let t = try tools()
    #expect(ok(t, "run", ["seconds": 0.5]).contains("frame"))
    ok(t, "assemble", ["address": "$8000", "source": "main: ld b,0\nloop: inc b\n jr loop", "write": true])
    ok(t, "set_register", ["name": "pc", "value": "$8000"])
    ok(t, "add_breakpoint", ["address": "loop", "condition": "b == 9"])
    #expect(ok(t, "continue").contains("Reached loop"))
    #expect(ok(t, "evaluate", ["expression": "b"]).contains("\"value\" : 9"))
    #expect(ok(t, "disassemble", ["count": 1]).contains("→ 8002"))
    ok(t, "step_back", ["count": 2])
    #expect(ok(t, "evaluate", ["expression": "b"]).contains("\"value\" : 8"))
    ok(t, "delete_breakpoint", ["all": true])
    // INC B is 4, JR 12. (With interrupts off, or one might be in it.)
    ok(t, "write_memory", ["address": "$8000", "hex": "F3 00"])
    ok(t, "set_register", ["name": "pc", "value": "$8000"])
    #expect(ok(t, "measure_cycles", ["start": "loop", "end": "loop", "repeat": 5]).contains("16 cycles"))
    #expect(ok(t, "registers").contains("pc=$8002"))
    #expect(ok(t, "regions").contains("$"))
    let shot = (t.call("screenshot", [:])["content"] as! [[String: Any]])[0]
    #expect(Data(base64Encoded: shot["data"] as? String ?? "")?.starts(with: [0x89, 0x50, 0x4E, 0x47]) == true)
}

@Test func typesAndWritesBASIC() throws {
    let t = try tools()
    #expect(ok(t, "type_text", ["text": "PRINT 6*7\n"]).contains("42"))
    ok(t, "set_listing", ["text": "10 LET score=99\n20 PRINT \"over\": PAUSE 5: GO TO 20", "run": true])
    ok(t, "run", ["seconds": 2])
    #expect(ok(t, "read_screen").contains("over"))
    #expect(ok(t, "basic_listing").contains("20 PRINT \"over\""))
    #expect(ok(t, "basic_variables").contains("score"))
    #expect(ok(t, "basic_evaluate", ["expression": "score/3"]) == "33")
    ok(t, "press_keys", ["keys": ["break"]])
}

@Test func debugsBASIC() throws {
    let t = try tools()
    ok(t, "set_listing", ["text": try String(contentsOf: programs.appendingPathComponent("count.bas"), encoding: .utf8)])
    ok(t, "basic_set_breakpoint", ["line": 110, "condition": "score = 3"])
    ok(t, "basic_set_breakpoint", ["line": 100, "log": "score={score}"])
    ok(t, "basic_stop_on_errors")
    #expect(ok(t, "type_text", ["text": "RUN\n", "after": 5]).contains("Reached line 110"))
    #expect(ok(t, "basic_evaluate", ["expression": "score"]) == "3")
    #expect(ok(t, "debug_log").contains("score=2"))
    #expect(ok(t, "basic_step", ["kind": "out"]).contains("At line 30"))
    #expect(ok(t, "basic_step", ["kind": "over", "count": 2]).contains("At line 2"))
    #expect(ok(t, "basic_list_breakpoints").contains("if score = 3"))
    ok(t, "basic_delete_breakpoint", ["all": true])
    #expect(ok(t, "continue", ["seconds": 10]).lowercased().contains("variable not found"))
    #expect(ok(t, "basic_where").contains("At line 50"))
}

@Test(arguments: Model.all.map(\.id)) func everyModelStarts(_ id: String) throws {
    let t = try tools(id)
    #expect(ok(t, "status").contains("\"model\" : \"\(id)\""))
    #expect(!ok(t, "read_screen").isEmpty)
    ok(t, "options_fitted"); ok(t, "hardware"); ok(t, "registers"); ok(t, "disassemble")
    ok(t, "keep"); ok(t, "run"); ok(t, "restore")
}

@Test func worksDrivesAndPrinters() throws {
    let t = try tools("plus3"), folder = FileManager.default.temporaryDirectory.appendingPathComponent("macspectrum-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    ok(t, "disc", ["do": "blank"])
    #expect(ok(t, "disc", ["do": "add", "path": programs.appendingPathComponent("count.bas").path, "name": "count"]).contains("COUNT"))
    ok(t, "disc", ["do": "rename", "name": "count", "to": "tally"])
    let back = folder.appendingPathComponent("back.bas"), image = folder.appendingPathComponent("disc.dsk")
    ok(t, "disc", ["do": "extract", "name": "tally", "path": back.path])
    #expect(try String(contentsOf: back, encoding: .utf8).contains("10 LET score=0"))
    ok(t, "disc", ["do": "save", "path": image.path])
    #expect(FilePreview.html(image).contains("TALLY"))

    ok(t, "power_cycle", ["model": "48k"])
    ok(t, "set_machine", ["options": ["zxprinter": true, "if1": true]])
    #expect(ok(t, "disc", ["do": "blank", "title": "Tests"]).contains("Tests"))
    ok(t, "run_until_idle")
    ok(t, "type_text", ["text": "LPRINT \"HELLO\": LLIST\n", "after": 3])
    let r = t.call("printer_output", [:])
    #expect((r["content"] as? [[String: Any]])?.first?["type"] as? String == "image", "\(text(r))")
    let sna = folder.appendingPathComponent("x.sna")
    ok(t, "save_snapshot", ["path": sna.path])
    #expect(FilePreview.html(sna).contains("data:image/png"))
}

@Test func mistakesAreExplained() throws {
    let t = try tools()
    for (n, a) in [("nope", [:]), ("press_keys", ["keys": ["triangle"]]), ("open", [:]), ("open", ["path": "/nowhere.dsk"]), ("evaluate", ["expression": "1 +"]), ("status", ["machine": "7"]),
                   ("basic_set_breakpoint", ["line": 10, "condition": "1 +"]), ("start_recording", ["path": "/tmp/x.mp4"]), ("set_machine", ["model": "c64"])] as [(String, [String: Any])] {
        let r = t.call(n, a)
        #expect(r["isError"] as? Bool == true && !text(r).isEmpty, "\(n)")
    }
}
