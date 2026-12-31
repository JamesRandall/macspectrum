import Foundation

/// The guide pages and their files.
enum Guide {
    struct Page: Identifiable, Hashable {
        var id: String
        var title: String
        var symbol: String
    }

    /// In reading order.
    static let order: [(String, String)] = [
        ("getting-started", "power"), ("machines", "desktopcomputer"), ("hardware", "memorychip"), ("games", "books.vertical"), ("keyboard", "keyboard"), ("debugging", "ladybug"),
        ("networking", "point.3.connected.trianglepath.dotted"), ("agents", "brain"), ("vscode", "chevron.left.forwardslash.chevron.right"), ("shortcuts", "command"), ("credits", "heart"),
    ]
    static let folder = AppSettings.resource("guides")

    static let pages: [Page] = order.compactMap { id, symbol in
        guard let text = text(id) else { return nil }
        let title = text.split(separator: "\n").first { $0.hasPrefix("# ") }.map { String($0.dropFirst(2)) } ?? id
        return Page(id: id, title: title, symbol: symbol)
    }

    static func text(_ id: String) -> String? { (folder?.appendingPathComponent("\(id).md")).flatMap { try? String(contentsOf: $0, encoding: .utf8) }.map(here) }
    #if os(Linux)
    private static func here(_ s: String) -> String { GuideWindow.here(s) }
    #else
    private static func here(_ s: String) -> String { s }
    #endif

    static func document(_ id: String) -> [GuideBlock]? {
        text(id).map { GuideBlock.parse($0, base: folder) }
    }
}

/// A Markdown block, as the guides use them.
enum GuideBlock: Hashable {
    case heading(Int, String)
    case paragraph(String)
    case bullets([String])
    case numbered([String])
    case code(String)
    case quote(String)
    case table([[String]])
    case image(URL, String)
    case rule

    static func parse(_ text: String, base: URL?) -> [GuideBlock] {
        var blocks: [GuideBlock] = []
        var lines = text.components(separatedBy: "\n")[...]
        var paragraph: [String] = []
        func flush() {
            if !paragraph.isEmpty {
                blocks.append(.paragraph(paragraph.joined(separator: " ")))
                paragraph = []
            }
        }
        while let line = lines.popFirst() {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                flush()
                var code: [String] = []
                while let next = lines.popFirst(), !next.trimmingCharacters(in: .whitespaces).hasPrefix("```") {
                    code.append(next)
                }
                blocks.append(.code(code.joined(separator: "\n")))
            } else if trimmed.isEmpty {
                flush()
            } else if let level = trimmed.firstIndex(where: { $0 != "#" }).map({ trimmed.distance(from: trimmed.startIndex, to: $0) }),
                      level > 0, level <= 4, trimmed.dropFirst(level).hasPrefix(" ") {
                flush()
                blocks.append(.heading(level, String(trimmed.dropFirst(level + 1))))
            } else if trimmed == "---" {
                flush()
                blocks.append(.rule)
            } else if trimmed.hasPrefix("!["), let close = trimmed.firstIndex(of: "]"),
                      let open = trimmed[close...].firstIndex(of: "("), trimmed.hasSuffix(")") {
                flush()
                let alt = String(trimmed[trimmed.index(trimmed.startIndex, offsetBy: 2)..<close])
                let path = String(trimmed[trimmed.index(after: open)..<trimmed.index(before: trimmed.endIndex)])
                if let base { blocks.append(.image(base.appendingPathComponent(path), alt)) }
            } else if trimmed.hasPrefix("|") {
                flush()
                var rows = [trimmed]
                while let next = lines.first, next.trimmingCharacters(in: .whitespaces).hasPrefix("|") {
                    rows.append(next.trimmingCharacters(in: .whitespaces))
                    lines.removeFirst()
                }
                // A \| in a cell is a literal bar, not a column.
                let cells = rows.map { row in
                    row.replacingOccurrences(of: "\\|", with: "\u{1}")
                        .trimmingCharacters(in: CharacterSet(charactersIn: "|"))
                        .components(separatedBy: "|")
                        .map { $0.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "\u{1}", with: "|") }
                }
                // Drop the |---|---| separator.
                blocks.append(.table(cells.filter { !$0.allSatisfy { $0.allSatisfy { "-: ".contains($0) } } }))
            } else if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") {
                flush()
                var items = [String(trimmed.dropFirst(2))]
                while let next = lines.first {
                    let t = next.trimmingCharacters(in: .whitespaces)
                    if t.hasPrefix("- ") || t.hasPrefix("* ") {
                        items.append(String(t.dropFirst(2)))
                    } else if !t.isEmpty && next.hasPrefix("  ") {
                        items[items.count - 1] += " " + t
                    } else {
                        break
                    }
                    lines.removeFirst()
                }
                blocks.append(.bullets(items))
            } else if let dot = trimmed.firstIndex(of: "."), trimmed[..<dot].allSatisfy(\.isNumber), !trimmed[..<dot].isEmpty,
                      trimmed[trimmed.index(after: dot)...].hasPrefix(" ") {
                flush()
                var items = [String(trimmed[trimmed.index(dot, offsetBy: 2)...])]
                while let next = lines.first {
                    let t = next.trimmingCharacters(in: .whitespaces)
                    if let d = t.firstIndex(of: "."), t[..<d].allSatisfy(\.isNumber), !t[..<d].isEmpty, t[t.index(after: d)...].hasPrefix(" ") {
                        items.append(String(t[t.index(d, offsetBy: 2)...]))
                    } else if !t.isEmpty && next.hasPrefix("   ") {
                        items[items.count - 1] += " " + t
                    } else {
                        break
                    }
                    lines.removeFirst()
                }
                blocks.append(.numbered(items))
            } else if trimmed.hasPrefix(">") {
                flush()
                var quote = [String(trimmed.dropFirst()).trimmingCharacters(in: .whitespaces)]
                while let next = lines.first, next.trimmingCharacters(in: .whitespaces).hasPrefix(">") {
                    quote.append(String(next.trimmingCharacters(in: .whitespaces).dropFirst()).trimmingCharacters(in: .whitespaces))
                    lines.removeFirst()
                }
                blocks.append(.quote(quote.joined(separator: " ")))
            } else {
                paragraph.append(trimmed)
            }
        }
        flush()
        return blocks
    }
}
