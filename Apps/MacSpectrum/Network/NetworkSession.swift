import QuartzCore
import SinclairKit
import SwiftUI
import UniformTypeIdentifiers

/// A network to start from.
struct NetworkTemplate: Identifiable {
    struct Seat { var name: String, model = "48k", x: Double, y: Double, listing: String? }
    let id: String, name: String, about: String, symbol: String, seats: [Seat]

    static let all: [NetworkTemplate] = [
        .init(id: "message", name: "Two Spectrums, One Message", about: "One sends, the other listens. The programs are a few lines of BASIC on each: change them, and see.", symbol: "envelope", seats: [
            .init(name: "Sender", x: 0.27, y: 0.38, listing: """
            10 FORMAT "n";1
            20 PAPER 1: INK 7: BORDER 1: CLS
            30 PRINT "Station 1, sending": PRINT
            40 LET i=1
            50 OPEN #4;"n";2
            60 PRINT #4;"Message ";i;" from station 1"
            70 CLOSE #4
            80 POKE 23692,255
            90 PRINT "Sent message ";i
            100 LET i=i+1
            110 PAUSE 50
            120 GO TO 50
            """),
            .init(name: "Listener", x: 0.73, y: 0.38, listing: """
            10 FORMAT "n";2
            20 PAPER 4: INK 0: BORDER 4: CLS
            30 PRINT "Station 2, listening": PRINT
            40 OPEN #4;"n";1
            50 INPUT #4;a$
            60 CLOSE #4
            70 POKE 23692,255
            80 PRINT a$
            90 GO TO 40
            """),
        ]),
        .init(id: "classroom", name: "A Classroom", about: "The teacher sends a program to each pupil’s Spectrum, which loads it and runs it, as schools did.", symbol: "graduationcap", seats: [
            .init(name: "Teacher", x: 0.5, y: 0.2, listing: """
            10 FORMAT "n";1
            20 PAPER 6: INK 0: BORDER 6: CLS
            30 PRINT "The teacher's Spectrum": PRINT
            40 PRINT "Giving the class a moment...": PAUSE 200
            50 PRINT "Sending the lesson"
            60 SAVE *"n";0 LINE 100
            70 PRINT : PRINT "Sent. RUN sends it again.": STOP
            100 PRINT : REM Back to the screen: colours would still go to the network
            105 BORDER 1: PAPER 1: INK 7: CLS
            110 PRINT AT 0,9;"TODAY'S LESSON"
            120 RANDOMIZE : LET k=2+INT (RND*5)
            130 FOR a=0 TO 60 STEP .15
            140 LET r=a*1.2
            150 INK 2+INT (RND*6)
            160 PLOT 128+r*SIN a,84+r*COS (a*k/3)
            170 NEXT a
            180 GO TO 105
            """),
        ] + (0..<3).map { i in
            .init(name: "Pupil \(i + 1)", x: 0.18 + 0.32 * Double(i), y: 0.62, listing: """
            10 FORMAT "n";\(i + 2)
            20 BORDER 5: PAPER 5: CLS
            30 PRINT "Pupil \(i + 1), waiting for the lesson"
            40 LOAD *"n";0
            """)
        }),
        .init(id: "empty", name: "An Empty Network", about: "A wire, and two Spectrums with Interface 1s to do as you like with.", symbol: "plus", seats: [
            .init(name: "Spectrum 1", x: 0.27, y: 0.38, listing: nil), .init(name: "Spectrum 2", x: 0.73, y: 0.38, listing: nil),
        ]),
    ]
}

/// The network in the Network Studio: its machines, all on one wire.
@MainActor @Observable
final class NetworkSession {
    static let shared = NetworkSession()
    nonisolated static let fileType = "macspectrumnetwork"
    /// A document's machine: how it's set up, where it is, and where it had got to.
    struct Saved: Codable { var name: String, model: String, x: Double, y: Double, options: [String: Setting], program: String?, state: Data? }
    /// An option's value: true, 1 or "text".
    enum Setting: Codable {
        case on(Bool), number(Int), text(String)
        init(from d: Decoder) throws {
            let c = try d.singleValueContainer()
            if let b = try? c.decode(Bool.self) { self = .on(b) } else if let n = try? c.decode(Int.self) { self = .number(n) } else { self = .text(try c.decode(String.self)) }
        }
        func encode(to e: Encoder) throws {
            var c = e.singleValueContainer()
            switch self { case .on(let b): try c.encode(b); case .number(let n): try c.encode(n); case .text(let t): try c.encode(t) }
        }
        init?(_ v: Any) {
            if let n = v as? NSNumber { self = CFGetTypeID(n) == CFBooleanGetTypeID() ? .on(n.boolValue) : .number(n.intValue) } else if let t = v as? String { self = .text(t) } else { return nil }
        }
        var value: Any { switch self { case .on(let b): b; case .number(let n): n; case .text(let t): t } }
    }
    struct Document: Codable { var name: String, machines: [Saved] }

    private(set) var name = "Network"
    private(set) var stations: [Machine] = []
    var places: [UUID: CGPoint] = [:]
    var selected: UUID? { didSet { if let m = station(selected) { Fleet.shared.bring(m) } } }
    private(set) var file: URL?
    var error: String?
    private(set) var paused = false
    /// Which stations were on the wire, ten times a second for the last half a minute: a bit for each.
    private(set) var traffic: [UInt32] = []
    @ObservationIgnored private var runner: NetworkRunner?
    @ObservationIgnored private var timer: Timer?

    var isOpen: Bool { !stations.isEmpty }
    /// What was open when the studio was last closed.
    static var last: URL { AppSettings.folder("Networks").appendingPathComponent("Last.\(fileType)") }
    func station(_ id: UUID?) -> Machine? { stations.first { $0.id == id } }
    var isBusy: Bool { (traffic.last ?? 0) != 0 }

    // MARK: Building one

    private func fresh(_ n: String) {
        end()
        name = n
        runner = NetworkRunner()
        timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in MainActor.assumeIsolated { NetworkSession.shared.tick() } }
    }

    func begin(_ t: NetworkTemplate) {
        fresh(t.name)
        for s in t.seats {
            guard let m = add(s.model, name: s.name, at: CGPoint(x: s.x, y: s.y)) else { return }
            if let l = s.listing {
                do { try m.host?.ask { _ = try $0.command("set_listing", ["text": l, "run": true, "restart": true]) } } catch { self.error = "\(s.name): \(error.localizedDescription)" }
            }
        }
        selected = stations.first?.id
    }

    /// Another machine on the wire: a Spectrum with an Interface 1, or a QL.
    @discardableResult
    func add(_ model: String, name n: String? = nil, at p: CGPoint? = nil, options: [String: Any]? = nil) -> Machine? {
        if runner == nil { fresh("Network") }
        guard stations.count < 16, let x = Model.named(model) else { return nil }
        let m = Machine(id: UUID(), network: runner)
        m.model = x
        m.station = n ?? "\(WelcomeScreen.short(x)) \(stations.count + 1)"
        m.fitted = options ?? (x.family == .spectrum ? ["if1": true] : [:])
        guard m.switchOn() != nil else { error = m.error; return nil }
        if paused { m.pause() }
        stations.append(m)
        Fleet.shared.add(m)
        places[m.id] = p ?? CGPoint(x: 0.2 + 0.2 * Double(stations.count % 4), y: stations.count % 8 < 4 ? 0.38 : 0.7)
        if selected == nil { selected = m.id }
        return m
    }
    func remove(_ m: Machine) {
        stations.removeAll { $0 === m }
        places[m.id] = nil
        m.switchOff()
        Fleet.shared.remove(m)
        if selected == m.id { selected = stations.first?.id }
    }
    func rename(_ m: Machine, _ n: String) { if !n.isEmpty { m.station = n } }

    /// Switches everything off.
    func end() {
        timer?.invalidate()
        for m in stations { m.switchOff(); Fleet.shared.remove(m) }
        runner?.end()
        (runner, stations, places, traffic, file, paused, selected) = (nil, [], [:], [], nil, false, nil)
    }
    /// The studio's window's closed: it's kept, to carry on with.
    func putAway() {
        guard isOpen else { return }
        try? write(Self.last)
        end()
    }

    func togglePause() {
        paused.toggle()
        for m in stations { if paused { m.pause() } else { m.resume() } }
    }

    private func tick() {
        let now = CACurrentMediaTime()
        var bits: UInt32 = 0
        for (i, m) in stations.enumerated() where now - (m.host?.published.networkAt ?? 0) < 0.12 { bits |= 1 << i }
        traffic.append(bits)
        if traffic.count > 300 { traffic.removeFirst(traffic.count - 300) }
    }

    // MARK: As a document

    func write(_ u: URL) throws {
        let l = try stations.map { m -> Saved in
            let s = try m.host?.ask { try ($0.saveState() as NSData).compressed(using: .lz4) as Data }
            let p = places[m.id] ?? .zero
            return Saved(name: m.station ?? "", model: m.model.id, x: p.x, y: p.y, options: (m.fitted ?? [:]).compactMapValues(Setting.init), program: m.program?.path, state: s)
        }
        try JSONEncoder().encode(Document(name: name, machines: l)).write(to: u, options: .atomic)
    }
    func save() {
        guard file == nil else { attempt { try write(file!) }; return }
        let p = NSSavePanel()
        p.allowedContentTypes = [UTType(filenameExtension: Self.fileType)].compactMap(\.self)
        p.nameFieldStringValue = "\(name).\(Self.fileType)"
        guard p.runModal() == .OK, let u = p.url else { return }
        attempt { try write(u); (file, name) = (u, u.deletingPathExtension().lastPathComponent) }
    }
    func openFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [UTType(filenameExtension: Self.fileType)].compactMap(\.self)
        if p.runModal() == .OK, let u = p.url { Windows.open(.network); open(u) }
    }
    func open(_ u: URL) {
        attempt {
            let d = try JSONDecoder().decode(Document.self, from: Data(contentsOf: u))
            fresh(d.name)
            if u != Self.last { file = u }
            for s in d.machines {
                guard let m = add(s.model, name: s.name, at: CGPoint(x: s.x, y: s.y), options: s.options.mapValues(\.value)) else { continue }
                if let p = s.program, FileManager.default.fileExists(atPath: p) { _ = try? m.start(URL(fileURLWithPath: p), run: false) }
                if let z = s.state {
                    let state = try (z as NSData).decompressed(using: .lz4) as Data
                    try m.host?.ask { try $0.loadState(state) }
                }
            }
            selected = stations.first?.id
        }
    }
    private func attempt(_ f: () throws -> Void) { do { try f() } catch { self.error = error.localizedDescription } }
}
