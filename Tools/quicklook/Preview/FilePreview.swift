#if canImport(CoreGraphics)
import CoreGraphics
#endif
import Foundation
import SinclairKit

/// What's in a tape, disc, cartridge, snapshot or BASIC program, as a web page for Quick Look: whatever
/// the core's "look" says, so it follows as the core learns more.
public enum FilePreview {
    public static func html(_ file: URL) -> String {
        let name = file.lastPathComponent
        let size = (try? FileManager.default.attributesOfItem(atPath: file.path)[.size] as? Int64) ?? 0
        let weight = ByteCountFormatter.string(fromByteCount: size, countStyle: .file)
        do {
            guard let d = try Sinclair.command("look", ["path": file.path]) as? [String: Any] else { throw SinclairError("There’s nothing in it.") }
            return page(name, facts: facts(d) + [weight], body: body(d))
        } catch {
            // (Source and listings are only text.)
            if let t = text(file) { return page(name, facts: [weight], body: "<pre>\(escape(t))</pre>") }
            return page(name, facts: [weight], body: "<p>\(escape(error.localizedDescription))</p>")
        }
    }

    private static func text(_ u: URL) -> String? {
        guard let d = try? Data(contentsOf: u), d.count < 1 << 20, !d.contains(0) else { return nil }
        return String(data: d, encoding: .utf8) ?? String(data: d, encoding: .isoLatin1)
    }

    private static let kinds = ["tape": "Tape", "disc": "Disc", "microdrive": "Microdrive cartridge", "snapshot": "Snapshot", "cartridge": "Cartridge", "basic": "BASIC program", "code": "Machine code", "screen": "Screen"]
    /// (Shown their own way, or no use to anyone reading.)
    private static let plain: Set = ["about", "kind", "name", "models", "seconds", "text", "listing", "screen", "border", "registers", "pc"]

    private static func facts(_ d: [String: Any]) -> [String] {
        var out: [String] = []
        if let k = d["kind"] as? String { out.append(d["about"] as? String ?? kinds[k] ?? title(k)) }
        // Which it's best on. (A tape of a Spectrum's could be for any of them.)
        if let m = d["models"] as? [String], let first = m.first.flatMap(Model.named) { out.append(m.count > 4 ? "ZX Spectrum" : first.name) }
        if let s = d["seconds"] as? Double, s >= 1 { out.append("\(Int(s) / 60):" + String(format: "%02d", Int(s) % 60)) }
        for (k, v) in d.sorted(by: { $0.key < $1.key }) where !plain.contains(k) {
            switch v {
            case let n as NSNumber:
                let isFlag = CFGetTypeID(n) == CFBooleanGetTypeID()
                if isFlag { if n.boolValue { out.append(title(k)) } } else { out.append("\(title(k)): \(value(k, n))") }
            case let s as String where !s.isEmpty && !s.contains("\n") && s.count < 80: out.append("\(title(k)): \(s)")
            default: break
            }
        }
        return out
    }

    private static func body(_ d: [String: Any]) -> String {
        var out = ""
        if let png = screen(d) { out += "<p><img src=\"data:image/png;base64,\(png.base64EncodedString())\"></p>" }
        // Files first, as that's what people want to know.
        for (k, v) in d.sorted(by: { $0.key == "files" || $1.key != "files" && $0.key < $1.key }) where k != "models" {
            if let rows = v as? [[String: Any]], !rows.isEmpty { out += "<h2>\(title(k))</h2>" + table(rows) }
            if let lines = v as? [String], !lines.isEmpty { out += "<h2>\(title(k))</h2><pre>\(escape(lines.joined(separator: "\n")))</pre>" }
            if let t = v as? String, ["text", "listing"].contains(k) || t.contains("\n") { out += "<pre>\(escape(t))</pre>" }
        }
        if let r = d["registers"] as? [String: Any] {
            out += "<h2>Registers</h2><pre>" + r.sorted { $0.key < $1.key }.map { "\(escape($0.key.uppercased()))=\(value("address", $0.value))" }.joined(separator: " ") + "</pre>"
        }
        return out.isEmpty ? "<p>There’s nothing to show in it.</p>" : out
    }

    /// A Spectrum's screen, from a snapshot's memory, with some border.
    private static func screen(_ d: [String: Any]) -> Data? {
        guard let m = d["screen"] as? [Int], m.count == 6912 else { return nil }
        func colour(_ c: Int, _ bright: Bool) -> UInt32 {
            let v: UInt32 = bright ? 0xFF : 0xD7
            return 0xFF00_0000 | (c & 1 != 0 ? v << 16 : 0) | (c & 4 != 0 ? v << 8 : 0) | (c & 2 != 0 ? v : 0)
        }
        let edge = 16, width = 256 + edge * 2, height = 192 + edge * 2
        var px = [UInt32](repeating: colour(d["border"] as? Int ?? 7, false), count: width * height)
        for y in 0..<192 {
            for x in 0..<32 {
                let bits = m[(y & 0xC0) << 5 | (y & 7) << 8 | (y & 0x38) << 2 | x], a = m[6144 + y / 8 * 32 + x], bright = a & 64 != 0
                for i in 0..<8 { px[(y + edge) * width + edge + x * 8 + i] = colour(bits >> (7 - i) & 1 != 0 ? a & 7 : a >> 3 & 7, bright) }
            }
        }
        return CGImage.pixels(px, width: width, height: height)?.png
    }

    private static let order = ["name", "kind", "type", "length", "bytes", "size", "first", "load", "address", "entry", "seconds"]
    private static func table(_ rows: [[String: Any]]) -> String {
        let shown = rows.prefix(500)
        let columns = Set(shown.flatMap(\.keys)).filter { c in shown.contains { !($0[c] is NSNull || $0[c] is [Any] || $0[c] is [String: Any] || $0[c] == nil) } }
            .sorted { (order.firstIndex(of: $0) ?? 99, $0) < (order.firstIndex(of: $1) ?? 99, $1) }
        var h = "<table><tr>" + columns.map { "<th>\(title($0))</th>" }.joined() + "</tr>"
        for r in shown { h += "<tr>" + columns.map { "<td>\(escape(value($0, r[$0] ?? NSNull())))</td>" }.joined() + "</tr>" }
        return h + "</table>" + (rows.count > shown.count ? "<p class=dim>…and \(rows.count - shown.count) more.</p>" : "")
    }

    private static func title(_ k: String) -> String {
        let known = ["first": "Start or line", "seconds": "At"]
        if let t = known[k] { return t }
        var s = ""
        for c in k { if c.isUppercase { s += " " + c.lowercased() } else { s.append(c) } }
        return s.prefix(1).uppercased() + s.dropFirst()
    }
    private static func value(_ k: String, _ v: Any) -> String {
        guard let n = v as? NSNumber else { return v is NSNull || v is [Any] || v is [String: Any] ? "" : "\(v)" }
        if CFGetTypeID(n) == CFBooleanGetTypeID() { return n.boolValue ? "Yes" : "" }
        switch k {
        case "seconds": return "\(n.intValue / 60):" + String(format: "%02d", n.intValue % 60)
        case "address", "load", "entry", "pc": return String(format: "$%04X", n.intValue)
        case "free": return ByteCountFormatter.string(fromByteCount: n.int64Value, countStyle: .binary)
        default: return n.doubleValue == n.doubleValue.rounded() ? "\(n.int64Value)" : String(format: "%.2f", n.doubleValue)
        }
    }

    static func escape(_ s: String) -> String {
        s.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;").replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
    }

    private static func page(_ name: String, facts: [String], body: String) -> String {
        """
        <!doctype html><html><head><meta charset="utf-8"><title>\(escape(name))</title><style>
        :root { color-scheme: light dark; --dim: #6e6e73; --rule: #d2d2d7; --stripe: #f5f5f7; }
        @media (prefers-color-scheme: dark) { :root { --dim: #98989d; --rule: #3a3a3c; --stripe: #1c1c1e; } }
        body { font: 13px -apple-system, sans-serif; margin: 20px 24px; }
        h1 { font-size: 20px; margin: 0 0 2px; }
        h2 { font-size: 13px; margin: 24px 0 4px; color: var(--dim); font-weight: 600; }
        .dim { color: var(--dim); margin: 0 0 10px; }
        table { border-collapse: collapse; width: 100%; }
        th { text-align: left; font-weight: 600; color: var(--dim); border-bottom: 1px solid var(--rule); padding: 4px 8px; }
        td { padding: 3px 8px; font: 12px ui-monospace, Menlo, monospace; }
        tr:nth-child(odd) td { background: var(--stripe); }
        pre { font: 12px ui-monospace, Menlo, monospace; white-space: pre-wrap; }
        img { width: 100%; max-width: 640px; image-rendering: pixelated; }
        </style></head><body><h1>\(escape(name))</h1><p class="dim">\(escape(facts.joined(separator: " · ")))</p>\(body)</body></html>
        """
    }
}
