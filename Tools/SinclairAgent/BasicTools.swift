import Foundation
import SinclairKit

/// Debugging BASIC programs: breakpoints on lines, stepping by statement, stopping on errors, and variables.
extension SinclairTools {
    /// Where BASIC is, with its line.
    static func basicPlace(_ t: AgentSession, _ why: [String: Any]?) throws -> [String: Any] {
        let r = try t.command("listing") as? [String: Any] ?? [:], now = r["current"] as? Int ?? 0
        var out = (why?["text"] as? String).map { [$0] } ?? []
        if now > 0 {
            let line = (r["lines"] as? [[String: Any]] ?? []).first { $0["number"] as? Int == now }?["text"] as? String ?? ""
            let statement = (r["statement"] as? Int).map { ", statement \($0)" } ?? ""
            out.append("At line \(now)\(statement):\n  \(now) \(line)")
        } else { out.append("BASIC isn’t running a program.") }
        return textResult(out.joined(separator: "\n"))
    }

    static let basicTools: [Tool] = [
        Tool(name: "basic_listing", about: "The BASIC program in memory, as text, marking the line it's running (→) and breakpoints (●).",
             properties: ["first": number("The first line to list"), "last": number("The last")]) { t, a in
            let r = try t.command("listing") as? [String: Any] ?? [:], now = r["current"] as? Int ?? 0
            let stops = Set((try t.command("breakpoints") as? [[String: Any]] ?? []).filter { $0["kind"] as? String == "basic" }.compactMap { $0["address"] as? Int })
            let first = Int(double(a["first"]) ?? 0), last = Int(double(a["last"]) ?? 1e9)
            let l = (r["lines"] as? [[String: Any]] ?? []).filter { let n = $0["number"] as? Int ?? 0; return n >= first && n <= last }.map { d -> String in
                let n = d["number"] as? Int ?? 0
                return "\(n == now && now > 0 ? "→" : "")\(stops.contains(n) ? "●" : "")\(n) \(d["text"] ?? "")"
            }
            return textResult(l.isEmpty ? "There’s no program." : l.joined(separator: "\n"))
        },
        passes("set_listing", "Make some text the computer's BASIC program, all at once, and run it if asked. It's restarted first if it's running a program.",
               ["text": text("Numbered lines of the model's own BASIC: Sinclair BASIC, or the QL's SuperBASIC"), "run": flag("RUN it"), "restart": flag("Restart the computer first, whatever it's doing")], required: ["text"]),
        Tool(name: "basic_variables", about: "The BASIC program's variables and arrays, with their values.", properties: ["filter": text("Only names starting with this")]) { t, a in
            let l = try t.command("variables") as? [[String: Any]] ?? [], f = (a["filter"] as? String ?? "").lowercased()
            let out = l.filter { ($0["name"] as? String ?? "").lowercased().hasPrefix(f) }.map { "\($0["name"] ?? "") = \($0["value"] ?? "")   (\($0["kind"] ?? ""), at \(hex($0["address"])))" }
            return textResult(out.isEmpty ? "There are no variables\(f.isEmpty ? "" : " starting “\(f)”")." : out.joined(separator: "\n"))
        },
        Tool(name: "basic_set_breakpoint", about: "Stop a BASIC program as it starts a line. Conditions are BASIC, with the program's variables, such as score > 10 AND n$ = \"FRED\"; log writes a line for debug_log and carries on. Those two only work while a tool's running the computer. Then RUN the program (type_text) or continue.",
             properties: ["line": number("The line's number"), "condition": text("Only when this BASIC expression is true"), "ignore": number("Let it pass this many times first"),
                          "log": text("Don't stop: log this, with {expressions}, such as score={score}")], required: ["line"]) { t, a in
            let line = Int(double(a["line"]) ?? 0)
            let r = try t.machine.use { s in
                try t.basic.add(s, line: line, condition: a["condition"] as? String ?? "", log: a["log"] as? String ?? "", ignore: Int(double(a["ignore"]) ?? 0))
            }
            let l = (try t.command("listing") as? [String: Any])?["lines"] as? [[String: Any]] ?? []
            let missing = !l.isEmpty && !l.contains { $0["number"] as? Int == line }
            return textResult("Breakpoint \(r["id"] ?? 0) is on line \(line).\(missing ? " (The program has no line \(line).)" : "")")
        },
        Tool(name: "basic_list_breakpoints", about: "The breakpoints on lines of BASIC, how often each has been met, and whether errors stop it.") { t, _ in
            let all = try t.command("breakpoints") as? [[String: Any]] ?? []
            let l = all.filter { $0["kind"] as? String == "basic" }.map { b -> String in
                let id = b["id"] as? Int ?? 0, p = t.basic.points[id]
                var s = "\(id): line \(b["address"] ?? 0)"
                if let c = p?.condition ?? b["condition"] as? String, !c.isEmpty { s += " if \(c)" }
                if let g = p?.log ?? b["log"] as? String, !g.isEmpty { s += ", logging “\(g)”" }
                if let i = p?.ignore ?? b["ignore"] as? Int, i > 0 { s += ", ignoring the first \(i)" }
                return s + " (met \(p?.hits ?? b["hits"] as? Int ?? 0) times)\(b["enabled"] as? Bool == false ? ", off" : "")"
            }
            let errors = all.contains { $0["kind"] as? String == "basic_error" && $0["enabled"] as? Bool == true }
            return textResult((l.isEmpty ? ["There are none."] : l).joined(separator: "\n") + "\nErrors \(errors ? "stop" : "don’t stop") it.")
        },
        Tool(name: "basic_delete_breakpoint", about: "Delete a breakpoint on a line of BASIC, or all of them.", properties: ["id": number("Which"), "all": flag("All of them")]) { t, a in
            let l = (try t.command("breakpoints") as? [[String: Any]] ?? []).filter { $0["kind"] as? String == "basic" }.compactMap { $0["id"] as? Int }
            let id = (a["id"] as? NSNumber)?.intValue
            guard id != nil || a["all"] as? Bool == true else { throw SinclairError("Which one? It needs an “id”, or “all”.") }
            if let id, !l.contains(id) { throw SinclairError("There’s no BASIC breakpoint \(id).") }
            for i in id.map({ [$0] }) ?? l {
                _ = try t.command("delete_breakpoint", ["id": i])
                t.basic.forget(i)
            }
            return textResult("Deleted.")
        },
        Tool(name: "basic_stop_on_errors", about: "Whether a BASIC error stops the computer in the debugger, just before it's reported, with the line and variables as they were.",
             properties: ["on": flag("Stop on errors (true)")]) { t, a in
            let on = a["on"] as? Bool ?? true
            let there = (try t.command("breakpoints") as? [[String: Any]] ?? []).filter { $0["kind"] as? String == "basic_error" }.compactMap { $0["id"] as? Int }
            if on, there.isEmpty { _ = try t.command("add_breakpoint", ["kind": "basic_error"]) }
            for i in there { _ = try t.command(on ? "update_breakpoint" : "delete_breakpoint", ["id": i, "enabled": true]) }
            return textResult(on ? "BASIC’s errors stop it." : "BASIC’s errors don’t stop it.")
        },
        Tool(name: "basic_step", about: "Step a BASIC program that's running: into (the next statement, wherever it is), over (the next no deeper in subroutines or procedures) or out (until this one returns). Says where it is.",
             properties: ["kind": choice("How (over)", ["into", "over", "out"]), "count": number("How many (1, up to 1000)"), "timeout": number("Emulated seconds to wait for each (10)")]) { t, a in
            let k = ["into": "basic", "over": "basic_over", "out": "basic_out"][a["kind"] as? String ?? "over"]
            guard let k else { throw SinclairError("It’s “into”, “over” or “out”.") }
            var why: [String: Any]?
            for _ in 0..<min(max(Int(double(a["count"]) ?? 1), 1), 1000) {
                why = try t.go(["kind": k, "timeout": double(a["timeout"]) ?? 10])
                guard why?["kind"] as? String == "step" else { break }
                if try t.machine.use({ $0.object("status")["basicLine"] as? Int ?? 0 }) == 0 { break }
            }
            return try basicPlace(t, why ?? ["text": "It hasn’t got there yet, and has been left where it is."])
        },
        Tool(name: "basic_where", about: "Where the BASIC program is: its line and statement, and why it's stopped.") { t, _ in
            try basicPlace(t, try t.command("stop_reason") as? [String: Any])
        },
        Tool(name: "basic_evaluate", about: "Work out a BASIC expression with the program's variables: numbers, strings and slices, array elements, BASIC's operators, and functions such as LEN, INT, CODE, CHR$, VAL, STR$, PEEK and SIN. Nothing in the computer runs or changes.",
             properties: ["expression": text("Such as score / lives, or a$(1 TO 3)")], required: ["expression"]) { t, a in
            textResult(try t.machine.use { try BasicExpression.evaluate(a["expression"] as? String ?? "", BasicVariables($0)) }.description)
        },
    ]
}
