import Foundation
import SinclairKit

/// BASIC's expressions, worked out here with the program's variables, so that nothing in the machine's
/// disturbed: for breakpoints' conditions, log points and "evaluate".
public enum BasicValue: Equatable, CustomStringConvertible {
    case number(Double), string(String)
    public var description: String {
        switch self {
        case .number(let n): return n == n.rounded() && abs(n) < 1e15 ? String(Int64(n)) : String(format: "%.9g", n)
        case .string(let s): return "\"\(s)\""
        }
    }
    var isTrue: Bool { if case .number(let n) = self { return n != 0 }; return false }
}

struct BasicVariables {
    private var simple: [String: BasicValue] = [:]
    private var arrays: [String: (sizes: [Int], values: [BasicValue])] = [:]
    /// The first subscript: 0 on a QL, and 1 on the others.
    private let base: Int
    let peek: (Int) -> Int

    /// From the core's "variables": the innermost of a name comes first.
    init(_ l: [[String: Any]], base: Int = 1, peek: @escaping (Int) -> Int = { _ in 0 }) {
        self.base = base
        self.peek = peek
        for v in l {
            let name = (v["name"] as? String ?? "").lowercased().filter { $0 != " " }
            var text = "\(v["value"] ?? "")"
            // (A FOR loop's says where it's going, too.)
            if v["kind"] as? String == "loop", let end = text.range(of: " (") { text = String(text[..<end.lowerBound]) }
            if let open = name.firstIndex(of: "(") {
                let key = String(name[..<open])
                let sizes = name[name.index(after: open)...].dropLast().split(separator: ",").compactMap { Int($0) }
                if arrays[key] == nil, !sizes.isEmpty { arrays[key] = (sizes, Self.list(text)) }
            } else if simple[name] == nil { simple[name] = Self.value(text, isText: name.hasSuffix("$")) }
        }
    }
    init(_ s: Sinclair) {
        let ql = s.model.family == .ql
        self.init(s.list("variables"), base: ql ? 0 : 1, peek: { Int(s.peek(UInt32(truncatingIfNeeded: $0), 1)[0]) })
    }

    private static func value(_ t: String, isText: Bool) -> BasicValue {
        if t.count > 1, t.hasPrefix("\""), t.hasSuffix("\"") { return .string(String(t.dropFirst().dropLast())) }
        if !isText, let n = Double(t) { return .number(n) }
        return .string(t)
    }
    /// An array's, with commas between, as far as they were listed.
    private static func list(_ t: String) -> [BasicValue] {
        var out: [BasicValue] = [], word = "", quoted = false
        for c in (t.hasSuffix("…") ? String(t.dropLast()) : t) + "," {
            if c == "\"" { quoted.toggle() }
            if c == ",", !quoted {
                let w = word.trimmingCharacters(in: .whitespaces)
                if w.isEmpty { break }
                out.append(value(w, isText: false)); word = ""
            } else { word.append(c) }
        }
        return out
    }

    func value(_ name: String) throws -> BasicValue {
        guard let v = simple[name] else { throw SinclairError("There’s no variable called “\(name)” (yet).") }
        return v
    }
    func isArray(_ name: String) -> Bool { arrays[name] != nil }
    func element(_ name: String, _ at: [Int]) throws -> BasicValue {
        guard let a = arrays[name] else { throw SinclairError("There’s no array called “\(name)”.") }
        // (A string array's last subscript is a character in it, and can be left out.)
        let sizes = name.hasSuffix("$") && at.count == a.sizes.count - 1 ? Array(a.sizes.dropLast()) : a.sizes
        guard at.count == sizes.count else { throw SinclairError("“\(name)” has \(a.sizes.count) subscripts.") }
        var i = 0
        for (n, size) in zip(at, sizes) {
            // (Sizes on a QL are of the last one: DIM a(10) has eleven.)
            guard n >= base, n <= size else { throw SinclairError("There’s no \(name)(\(at.map(String.init).joined(separator: ","))).") }
            i = i * (size - base + 1) + n - base
        }
        guard i < a.values.count else { throw SinclairError("That’s too far into “\(name)” to see from here: look in memory.") }
        return a.values[i]
    }
}

struct BasicExpression {
    private enum Token: Equatable { case number(Double), text(String), name(String), sign(String) }
    private let tokens: [Token]
    private var at = 0
    private let variables: BasicVariables
    private var depth = 0

    static func evaluate(_ text: String, _ v: BasicVariables) throws -> BasicValue {
        var e = BasicExpression(tokens: try scan(text), variables: v)
        let r = try e.binary(0)
        if e.at < e.tokens.count { throw SinclairError("BASIC wouldn’t follow “\(text)”.") }
        return r
    }
    /// A log point's text, with each {expression} worked out.
    static func fill(_ text: String, _ v: BasicVariables) -> String {
        var out = "", rest = Substring(text)
        while let open = rest.firstIndex(of: "{"), let close = rest[open...].firstIndex(of: "}") {
            let inner = String(rest[rest.index(after: open)..<close])
            out += rest[..<open]
            if let r = try? evaluate(inner, v) {
                if case .string(let s) = r { out += s } else { out += r.description }
            } else { out += "{\(inner)?}" }
            rest = rest[rest.index(after: close)...]
        }
        return out + rest
    }

    private init(tokens: [Token], variables: BasicVariables) { self.tokens = tokens; self.variables = variables }

    private static func scan(_ text: String) throws -> [Token] {
        var out: [Token] = []
        let s = Array(text)
        var i = 0
        while i < s.count {
            let c = s[i]
            if c.isWhitespace { i += 1; continue }
            if c == "\"" {
                var t = ""
                i += 1
                while true {
                    guard i < s.count else { throw SinclairError("There’s a quote missing.") }
                    // (Two are one.)
                    if s[i] == "\"" { if i + 1 < s.count, s[i + 1] == "\"" { i += 1 } else { break } }
                    t.append(s[i]); i += 1
                }
                i += 1
                out.append(.text(t))
            } else if c.isASCII, c.isNumber || c == "." {
                var t = ""
                while i < s.count, s[i].isASCII, s[i].isNumber || s[i] == "." || "eE".contains(s[i]) || "+-".contains(s[i]) && "eE".contains(t.last ?? " ") { t.append(s[i]); i += 1 }
                guard let n = Double(t) else { throw SinclairError("“\(t)” isn’t a number.") }
                out.append(.number(n))
            } else if c.isLetter {
                var t = ""
                while i < s.count, s[i].isLetter || s[i].isNumber || s[i] == "_" { t.append(s[i]); i += 1 }
                if i < s.count, "$%".contains(s[i]) { t.append(s[i]); i += 1 }
                out.append(.name(t.lowercased()))
            } else {
                let two = i + 1 < s.count ? String([c, s[i + 1]]) : ""
                if ["<=", ">=", "<>", "==", "**"].contains(two) { out.append(.sign(two == "**" ? "^" : two)); i += 2 } else { out.append(.sign(c == "↑" ? "^" : String(c))); i += 1 }
            }
        }
        return out
    }

    private static let strengths: [String: Int] = ["or": 2, "xor": 2, "and": 3, "=": 5, "==": 5, "<>": 5, "<": 5, ">": 5, "<=": 5, ">=": 5, "+": 6, "-": 6, "&": 6, "*": 8, "/": 8, "div": 8, "mod": 8, "^": 10]

    private mutating func binary(_ min: Int) throws -> BasicValue {
        depth += 1
        defer { depth -= 1 }
        if depth > 100 { throw SinclairError("That’s too deeply nested.") }
        var a = try unary()
        while at < tokens.count {
            let op: String
            switch tokens[at] {
            case .sign(let s), .name(let s): op = s
            default: return a
            }
            guard let p = Self.strengths[op], p > min else { return a }
            at += 1
            a = try Self.apply(op, a, binary(p))
        }
        return a
    }

    private static func apply(_ op: String, _ a: BasicValue, _ b: BasicValue) throws -> BasicValue {
        func truth(_ v: Bool) -> BasicValue { .number(v ? 1 : 0) }
        if case .string(let x) = a, case .string(let y) = b {
            switch op {
            case "+", "&": return .string(x + y)
            case "=": return truth(x == y)
            // (The QL's “about the same as”.)
            case "==": return truth(x.lowercased() == y.lowercased())
            case "<>": return truth(x != y)
            case "<": return truth(x < y)
            case ">": return truth(x > y)
            case "<=": return truth(x <= y)
            case ">=": return truth(x >= y)
            default: throw SinclairError("That doesn’t work with strings.")
            }
        }
        if case .string(let x) = a, op == "and" { return .string(b.isTrue ? x : "") }
        guard case .number(let x) = a, case .number(let y) = b else { throw SinclairError("That mixes a number with a string.") }
        switch op {
        case "+": return .number(x + y)
        case "-": return .number(x - y)
        case "*": return .number(x * y)
        case "/", "div", "mod":
            if y == 0 { throw SinclairError("That divides by zero.") }
            return .number(op == "/" ? x / y : op == "div" ? (x / y).rounded(.down) : x - y * (x / y).rounded(.down))
        case "^": return .number(pow(x, y))
        case "=": return truth(x == y)
        case "==": return truth(abs(x - y) <= abs(x) * 1e-7)
        case "<>": return truth(x != y)
        case "<": return truth(x < y)
        case ">": return truth(x > y)
        case "<=": return truth(x <= y)
        case ">=": return truth(x >= y)
        // As Sinclair's go: the first number, or 0; and 1, or the first.
        case "and": return .number(y != 0 ? x : 0)
        case "or": return .number(y != 0 ? 1 : x)
        case "xor": return truth((x != 0) != (y != 0))
        default: throw SinclairError("“\(op)” isn’t something BASIC does.")
        }
    }

    private mutating func eat(_ s: String) -> Bool {
        guard at < tokens.count, tokens[at] == .sign(s) else { return false }
        at += 1
        return true
    }
    private mutating func need(_ s: String) throws { if !eat(s) { throw SinclairError("There’s a “\(s)” missing.") } }

    private mutating func unary() throws -> BasicValue {
        guard at < tokens.count else { throw SinclairError("There’s something missing at the end.") }
        let t = tokens[at]
        at += 1
        switch t {
        case .number(let n): return .number(n)
        case .text(let s): return try slice(.string(s))
        case .sign("("):
            let v = try binary(0)
            try need(")")
            return try slice(v)
        case .sign("-"): return .number(-(try number(9)))
        case .sign("+"): return .number(try number(9))
        case .sign(let s): throw SinclairError("Didn’t expect “\(s)”.")
        case .name("not"): return .number(try number(4) == 0 ? 1 : 0)
        case .name("pi"): return .number(.pi)
        case .name(let n):
            if let f = Self.functions[n] { return try f(argument(), variables) }
            guard variables.isArray(n), at < tokens.count, tokens[at] == .sign("(") else { return try slice(variables.value(n)) }
            at += 1
            var i: [Int] = []
            repeat { i.append(Int(try number(0))) } while eat(",")
            try need(")")
            return try slice(variables.element(n, i))
        }
    }
    /// What a function's given: brackets, or the next thing.
    private mutating func argument() throws -> BasicValue { try binary(10) }
    private mutating func number(_ min: Int) throws -> Double {
        guard case .number(let n) = try binary(min) else { throw SinclairError("That should be a number.") }
        return n
    }
    /// (n TO m) after a string.
    private mutating func slice(_ v: BasicValue) throws -> BasicValue {
        guard case .string(let s) = v, eat("(") else { return v }
        let c = Array(s)
        var from = 1, to = c.count
        let isTo = { (e: BasicExpression) in e.at < e.tokens.count && e.tokens[e.at] == .name("to") }
        if !isTo(self), at < tokens.count, tokens[at] != .sign(")") { from = Int(try number(0)); if !isTo(self) { to = from } }
        if isTo(self) { at += 1; if at < tokens.count, tokens[at] != .sign(")") { to = Int(try number(0)) } }
        try need(")")
        if to < from { return .string("") }
        guard from >= 1, to <= c.count else { throw SinclairError("That’s outside the string.") }
        return try slice(.string(String(c[from - 1..<to])))
    }

    private static func maths(_ f: @escaping (Double) -> Double) -> (BasicValue, BasicVariables) throws -> BasicValue {
        { v, _ in
            guard case .number(let n) = v else { throw SinclairError("That should be a number.") }
            let r = f(n)
            if !r.isFinite { throw SinclairError("BASIC can’t work that out.") }
            return .number(r)
        }
    }
    private static func string(_ f: @escaping (String) throws -> BasicValue) -> (BasicValue, BasicVariables) throws -> BasicValue {
        { v, _ in
            guard case .string(let s) = v else { throw SinclairError("That should be a string.") }
            return try f(s)
        }
    }
    private static let functions: [String: (BasicValue, BasicVariables) throws -> BasicValue] = [
        "int": maths { $0.rounded(.down) }, "abs": maths(abs), "sgn": maths { $0 > 0 ? 1 : $0 < 0 ? -1 : 0 }, "sqr": maths(sqrt), "sqrt": maths(sqrt),
        "sin": maths(sin), "cos": maths(cos), "tan": maths(tan), "asn": maths(asin), "acs": maths(acos), "atn": maths(atan), "asin": maths(asin), "acos": maths(acos), "atan": maths(atan),
        "ln": maths(log), "exp": maths(exp),
        "len": string { .number(Double($0.count)) }, "code": string { .number(Double($0.unicodeScalars.first?.value ?? 0)) },
        "val": string { guard let n = Double($0.trimmingCharacters(in: .whitespaces)) else { throw SinclairError("“\($0)” isn’t a number.") }; return .number(n) },
        "chr$": { v, _ in
            guard case .number(let n) = v, let c = UnicodeScalar(UInt32(max(0, min(n, 255)))) else { throw SinclairError("That should be a number.") }
            return .string(String(Character(c)))
        },
        "str$": { v, _ in .string(v.description) },
        "peek": { v, vars in
            guard case .number(let n) = v, abs(n) < 1e9 else { throw SinclairError("That should be an address.") }
            return .number(Double(vars.peek(Int(n))))
        },
    ]
}

/// Line breakpoints whose conditions and logs are in BASIC. The core stops at them all; this
/// says which stops are real. So they only work while something here's running the machine.
final class BasicPoints {
    struct Point { var line = 0, condition = "", log = "", ignore = 0, hits = 0 }
    private(set) var points: [Int: Point] = [:]
    private(set) var log: [(number: Int, text: String)] = []
    private var logged = 0

    /// Adds one, checking its condition as well as can be before the program's run. The core's answer.
    func add(_ s: Sinclair, line: Int, condition: String, log: String, ignore: Int) throws -> [String: Any] {
        if condition.isEmpty, log.isEmpty { return try s.command("add_breakpoint", ["kind": "basic", "line": line, "ignore": ignore]) as? [String: Any] ?? [:] }
        if !condition.isEmpty {
            // (A variable that isn't there yet is fine.)
            do { _ = try BasicExpression.evaluate(condition, BasicVariables(s)) } catch let e as SinclairError where !e.message.hasPrefix("There’s no ") { throw e } catch {}
        }
        let r = try s.command("add_breakpoint", ["kind": "basic", "line": line]) as? [String: Any] ?? [:]
        points[r["id"] as? Int ?? 0] = Point(line: line, condition: condition, log: log, ignore: ignore)
        return r
    }
    func forget(_ id: Int?) { if let id { points[id] = nil } else { points = [:] } }

    /// Whether a stop's one of these that should have been let by.
    func passes(_ why: [String: Any], _ machine: AgentMachine) throws -> Bool {
        guard let id = why["breakpoint"] as? Int, var p = points[id] else { return false }
        let v = try machine.use { BasicVariables($0) }
        // (One that can't be worked out isn't true: the program may not have got as far as the variable.)
        if !p.condition.isEmpty, (try? BasicExpression.evaluate(p.condition, v))?.isTrue != true { return true }
        p.hits += 1
        points[id] = p
        if p.hits <= p.ignore { return true }
        guard !p.log.isEmpty else { return false }
        logged += 1
        log.append((logged, BasicExpression.fill(p.log, v)))
        if log.count > 10_000 { log.removeFirst(1000) }
        return true
    }

    /// `advance`, going on past the ones that should be let by.
    func advance(_ machine: AgentMachine, _ seconds: Double, input: Keys? = nil) throws -> [String: Any]? {
        if points.isEmpty { return try machine.advance(seconds: seconds, input: input) }
        let (from, hz) = try machine.use { ($0.now, $0.hz) }
        var left = seconds, input = input
        while true {
            guard let why = try machine.advance(seconds: left, input: input) else { return nil }
            guard try passes(why, machine) else { return why }
            left = seconds - Double(try machine.use { $0.now } &- from) / hz
            // (The mouse only moves once.)
            input?.mouseX = 0; input?.mouseY = 0
            if left <= 0 { return nil }
        }
    }
    /// Holds these back while something steps, as a step ends wherever the core stops.
    func without<T>(_ machine: AgentMachine, _ body: () throws -> T) throws -> T {
        let ids = Array(points.keys)
        func set(_ on: Bool) throws { if !ids.isEmpty { try machine.use { s in for i in ids { _ = try? s.command("update_breakpoint", ["id": i, "enabled": on]) } } } }
        try set(false)
        defer { try? set(true) }
        return try body()
    }
}
