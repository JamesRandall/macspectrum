import AppKit
import SinclairKit
import SwiftUI

/// How a game's started once it's in.
enum StartMethod: Codable, Equatable, Hashable {
    /// As that sort of file is.
    case auto
    /// Types this at the prompt.
    case type(String)
    /// Leaves the rest to the user.
    case insert
}

/// A tape, disc or program of the user's own.
struct Game: Identifiable, Codable, Equatable {
    var id = UUID()
    var path: String
    var title: String
    /// What it is: tape, disc, microdrive, cartridge, snapshot, basic, code or source.
    var kind = ""
    /// The machine to play it on. None: whichever suits it.
    var model: String?
    var start = StartMethod.auto
    var notes: String?
    var controls: GameControls?
    var added = Date()
    var lastPlayed: Date?
    var url: URL { URL(fileURLWithPath: path) }
    var exists: Bool { FileManager.default.fileExists(atPath: path) }
    var classic: Classic? { Classic.matching(title: title) }
    var kindName: String {
        let k = ["tape": "Tape", "disc": "Disc", "microdrive": "Microdrive", "cartridge": "Cartridge", "snapshot": "Snapshot", "basic": "BASIC", "code": "Machine code", "source": "Machine code"][kind] ?? ""
        return [k, model.flatMap(Model.named)?.name].compactMap(\.self).filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

/// A program that comes with MacSpectrum: anything in resources/programs. programs.json there can say more about it.
struct Included: Identifiable {
    var file: String, title: String, detail: String, about: String, hue: Double, model: String?
    var id: String { file }
    var url: URL? { AppSettings.resource("programs/\(file)") }
    static let all: [Included] = {
        guard let f = AppSettings.resource("programs"), let l = try? FileManager.default.contentsOfDirectory(at: f, includingPropertiesForKeys: nil) else { return [] }
        let notes = ((try? JSONSerialization.jsonObject(with: Data(contentsOf: f.appendingPathComponent("programs.json")))) as? [[String: Any]] ?? [])
        let files = l.filter { Machine.mediaTypes.contains($0.pathExtension.lowercased()) }.map(\.lastPathComponent)
        let order = notes.compactMap { $0["file"] as? String }
        return files.sorted { a, b in (order.firstIndex(of: a) ?? 99, a) < (order.firstIndex(of: b) ?? 99, b) }.map { n in
            let d = notes.first { $0["file"] as? String == n } ?? [:], e = (n as NSString).pathExtension.lowercased()
            let title = d["title"] as? String ?? GameLibrary.tidy((n as NSString).deletingPathExtension)
            return Included(file: n, title: title, detail: d["detail"] as? String ?? ["bas": "BASIC", "asm": "Machine code"][e] ?? e.uppercased(), about: d["about"] as? String ?? "",
                            hue: d["hue"] as? Double ?? Double(title.unicodeScalars.reduce(7) { ($0 &* 31 &+ Int($1.value)) % 997 }) / 997, model: d["model"] as? String)
        }
    }()
}

/// The user's games. It only knows about files they've shown it: nothing's
/// downloaded.
@MainActor @Observable
final class GameLibrary {
    static let shared = GameLibrary()
    private(set) var games: [Game] = []
    private(set) var adding = false
    @ObservationIgnored private let file = AppSettings.folder.appendingPathComponent("Library.json")
    @ObservationIgnored private let covers = AppSettings.folder("Covers")
    @ObservationIgnored private var coverCache: [UUID: NSImage] = [:]

    init() {
        if let d = try? Data(contentsOf: file), let g = try? JSONDecoder().decode([Game].self, from: d) { games = g }
    }
    private func save() { try? JSONEncoder().encode(games).write(to: file, options: .atomic) }

    /// "Horace_Goes_Skiing (1982)(Sinclair Research)(Side A)" is Horace Goes Skiing (Side A).
    nonisolated static func tidy(_ name: String) -> String {
        var s = name.replacingOccurrences(of: "_", with: " ")
        let disc = s.range(of: #"\((disc|disk|side|tape|part) ?([a-d]|\d+)\b[^)]*\)"#, options: [.regularExpression, .caseInsensitive]).map { String(s[$0]) }
        s = s.replacingOccurrences(of: #"\s*[\(\[][^\)\]]*[\)\]]"#, with: "", options: .regularExpression)
        // "Legend, The" is The Legend.
        s = s.replacingOccurrences(of: #"^(.*), (The|A|An)\b(.*)$"#, with: "$2 $1$3", options: .regularExpression)
        if s == s.lowercased(), !s.contains(" ") { s = s.replacingOccurrences(of: "-", with: " ") }
        if s == s.lowercased() { s = s.capitalized }
        s = s.trimmingCharacters(in: .whitespaces)
        return (s.isEmpty ? name : s) + (disc.map { " " + $0 } ?? "")
    }

    nonisolated private static func read(_ u: URL) -> Game? {
        guard let d = try? Sinclair.command("look", ["path": u.path]) as? [String: Any] else { return nil }
        return Game(path: u.path, title: tidy(u.deletingPathExtension().lastPathComponent), kind: d["kind"] as? String ?? "")
    }

    nonisolated private static func files(in urls: [URL]) -> [URL] {
        var found: [URL] = []
        for u in urls {
            var dir: ObjCBool = false
            guard FileManager.default.fileExists(atPath: u.path, isDirectory: &dir) else { continue }
            if dir.boolValue {
                let e = FileManager.default.enumerator(at: u, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles, .skipsPackageDescendants])
                // (In a folder, a WAV's as likely to be music, and source part of something bigger.)
                while let f = e?.nextObject() as? URL { if !["wav", "asm", "bas", "bin", "rom", "img"].contains(f.pathExtension.lowercased()) { found.append(f) } }
            } else { found.append(u) }
        }
        return found.filter { Machine.mediaTypes.contains($0.pathExtension.lowercased()) }
    }

    /// Adds files, or everything in folders. A picture with a game's name is its cover.
    func add(_ urls: [URL]) async -> Int {
        adding = true
        defer { adding = false }
        let known = Set(games.map(\.path))
        let new = await Task.detached { Self.files(in: urls).filter { !known.contains($0.path) }.compactMap(Self.read) }.value
        games += new
        games.sort { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        save()
        for u in urls { if let i = Self.picture(u), let g = games.first(where: { $0.url.deletingPathExtension().lastPathComponent.lowercased() == u.deletingPathExtension().lastPathComponent.lowercased() }) { setCover(g, i) } }
        return new.count
    }

    func remove(_ g: Game) { games.removeAll { $0.id == g.id }; setCover(g, nil); save() }
    func update(_ g: Game) { change(g.id) { $0 = g }; games.sort { $0.title.localizedStandardCompare($1.title) == .orderedAscending } }
    func game(at u: URL) -> Game? { games.first { $0.path == u.path } }
    /// Only of the kinds pictures are: a .scr is a Spectrum's screen, not a Mac's picture.
    static func picture(_ u: URL) -> NSImage? { ["png", "jpg", "jpeg", "gif", "heic", "tif", "tiff", "webp", "bmp"].contains(u.pathExtension.lowercased()) ? NSImage(contentsOf: u) : nil }
    private func change(_ id: UUID, _ f: (inout Game) -> Void) {
        guard let i = games.firstIndex(where: { $0.id == id }) else { return }
        f(&games[i])
        save()
    }

    func played(_ u: URL, kind: String) {
        // (What comes with the app has its own shelf.)
        guard !kind.isEmpty, !Included.all.contains(where: { $0.url == u }) else { return }
        if !games.contains(where: { $0.path == u.path }) {
            games.append(Game(path: u.path, title: Self.tidy(u.deletingPathExtension().lastPathComponent), kind: kind))
            games.sort { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        }
        if let g = games.first(where: { $0.path == u.path }) { change(g.id) { $0.lastPlayed = .now } }
    }
    func title(for u: URL) -> String { games.first { $0.path == u.path }?.title ?? Self.tidy(u.deletingPathExtension().lastPathComponent) }
    func owned(_ c: Classic) -> Game? { games.first { $0.classic?.id == c.id && $0.exists } }
    var recent: [Game] { games.filter { $0.lastPlayed != nil && $0.exists }.sorted { $0.lastPlayed! > $1.lastPlayed! } }

    // MARK: Covers

    private func coverURL(_ g: Game) -> URL { covers.appendingPathComponent("\(g.id).png") }
    /// Their own picture, or one beside the file with its name (or "cover").
    func cover(_ g: Game) -> NSImage? {
        if let c = coverCache[g.id] { return c }
        let folder = g.url.deletingLastPathComponent(), name = g.url.deletingPathExtension().lastPathComponent
        let places = [coverURL(g)] + ["png", "jpg", "jpeg"].flatMap { [folder.appendingPathComponent("\(name).\($0)"), folder.appendingPathComponent("cover.\($0)")] }
        guard let i = places.lazy.compactMap({ NSImage(contentsOf: $0) }).first else { return nil }
        coverCache[g.id] = i
        return i
    }
    func setCover(_ g: Game, _ i: NSImage?) {
        coverCache[g.id] = i
        if let i, let t = i.tiffRepresentation, let png = NSBitmapImageRep(data: t)?.representation(using: .png, properties: [:]) { try? png.write(to: coverURL(g)) } else { try? FileManager.default.removeItem(at: coverURL(g)) }
        games = games
    }
}
