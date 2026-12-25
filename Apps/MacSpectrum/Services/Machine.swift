import AppKit
import SinclairAgent
import SinclairKit
import SwiftUI
import UniformTypeIdentifiers

/// A computer and its window (or its place on a network): what the menus,
/// toolbar, library and agents all work.
@MainActor @Observable
final class Machine: Identifiable {
    /// Something put in it: a tape, a disc or Microdrive cartridge, or a cartridge.
    struct Media: Equatable {
        var url: URL
        /// Where its changes go, if that's not where it came from.
        var file: URL
        @MainActor var title: String { GameLibrary.shared.title(for: url) }
    }

    nonisolated let id: UUID
    /// The one on a network's name there, and what runs it.
    var station: String?
    @ObservationIgnored let network: NetworkRunner?
    /// What agents call it.
    @ObservationIgnored lazy var number: Int = { Self.last += 1; return Self.last }()
    private static var last = 0
    /// What a network has fitted to it, where that's not what new machines have.
    @ObservationIgnored var fitted: [String: Any]?
    @ObservationIgnored private(set) var host: EmulatorHost?
    @ObservationIgnored weak var renderer: Renderer?
    private(set) var isOn = false
    var model: Model
    /// What was last started.
    private(set) var program: URL?
    private(set) var tape: Media?
    private(set) var drives: [Media?] = [nil, nil]
    private(set) var cartridge: Media?
    private(set) var paused = false
    private(set) var fullSpeed = false
    /// Why the debugger stopped it, while it's stopped.
    private(set) var stopReason: String?
    private(set) var stopNumber = 0
    private(set) var recording: URL?
    @ObservationIgnored private var recorder: VideoRecorder?
    var error: String?
    /// A passing message over the picture.
    private(set) var notice: String?
    var showingTimeline = false
    private(set) var lights: Lights = []
    private(set) var hurrying = false
    private(set) var speed = 0.0
    /// Goes up when what's in it is changed, by anyone.
    private(set) var mediaNumber = 0
    /// And when what's fitted is.
    private(set) var hardwareNumber = 0
    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var pausedByBackground = false
    @ObservationIgnored let debugger = DebuggerModel()

    nonisolated static let tapeTypes = ["tap", "tzx", "csw", "wav", "p", "81", "p81", "o", "80"], driveTypes = ["dsk", "edsk", "mdr", "mdv", "mdi", "trd", "scl", "mgt", "img", "win"]
    nonisolated static let snapshotTypes = ["z80", "sna", "szx"], programTypes = ["bas", "asm", "bin", "scr", "rom"]
    nonisolated static let stateType = "macspectrumstate"
    nonisolated static let mediaTypes = tapeTypes + driveTypes + snapshotTypes + programTypes + ["qlpak", "zip"]
    nonisolated static func canOpen(_ u: URL) -> Bool { (mediaTypes + [stateType]).contains(u.pathExtension.lowercased()) }

    init(id: UUID, network: NetworkRunner? = nil) {
        (self.id, self.network) = (id, network)
        model = Model.named(AppSettings.shared.model) ?? .standard
        debugger.machine = self
    }

    var title: String { program.map { GameLibrary.shared.title(for: $0) } ?? station ?? model.name }
    var isFront: Bool { Fleet.shared.front === self }
    /// The game in it has controls of its own.
    var controls: GameControls? { program.flatMap { GameLibrary.shared.game(at: $0)?.controls } }
    /// A disc drive, or a Microdrive, or neither.
    var drivesAreMicrodrives: Bool { model.id != "plus3" }
    func driveName(_ d: Int) -> String { model.id == "plus3" ? "Drive \(d == 0 ? "A" : "B")" : "Drive \(d + 1)" }

    // MARK: On and off

    /// Switches it on, if it isn't.
    @discardableResult
    func switchOn() -> EmulatorHost? {
        if let host { return host }
        guard self !== Fleet.shared.idle else { return nil }
        do {
            let s = AppSettings.shared
            let c = try AppSettings.makeComputer(model.id)
            // (The QL has a clock.)
            try c.command("options", s.options.merging(["timeZone": TimeZone.current.secondsFromGMT() / 60]) { $1 })
            if let f = fitted ?? s.fitted[model.id], !f.isEmpty {
                // (A ROM file could have been moved: it can do without.)
                for (k, v) in Self.inOrder(f) { _ = try? c.command("set_machine", [k: v]) }
            }
            let h = EmulatorHost(c, network: network)
            h.onStop = { [weak self] r, agent in Task { @MainActor in self?.stopped(r, byAgent: agent) } }
            h.onDriveSaved = { [weak self] u, e in Task { @MainActor in if let e { self?.error = "“\(u.lastPathComponent)” couldn’t be saved: \(e.localizedDescription)" } else { self?.mediaNumber += 1 } } }
            h.onPrinted = { b, d in Task { @MainActor in PrintCentre.shared.print(b, dots: d) } }
            h.setFastTape(s.fastTape)
            host = h
            (isOn, paused, stopReason) = (true, false, nil)
            applyVolume()
            renderer?.host = h
            InputCenter.shared.update()
            timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.tick() } }
            AppAgent.shared.start()
            return h
        } catch {
            self.error = error.localizedDescription
            return nil
        }
    }

    /// The window's closed: remembers where the game was, and switches off.
    func switchOff() {
        guard let h = host else { return }
        saveResume()
        if recording != nil { toggleRecording() }
        h.shutDown()
        timer?.invalidate()
        host = nil
        renderer?.host = nil
        isOn = false
        emptied()
        (stopReason, notice, lights) = (nil, nil, [])
    }
    /// Nothing's in it.
    private func emptied() { (program, tape, drives, cartridge) = (nil, nil, [nil, nil], nil) }

    func optionsChanged() {
        let s = AppSettings.shared, o = s.options
        host?.setFastTape(s.fastTape)
        host?.send { _ = try? $0.command("options", o) }
        InputCenter.shared.update()
    }

    /// Swaps it for another, switched on, with what was last fitted to one of those.
    func change(to id: String) {
        guard let m = Model.named(id) else { return }
        AppSettings.shared.model = id
        guard let h = host else { model = m; return }
        saveResume()
        self.do {
            try swap(h, m)
            emptied()
            resume()
            say(m.name)
        }
    }
    /// ROMs first: some interfaces won't go in without theirs.
    private static func inOrder(_ f: [String: Any]) -> [(key: String, value: Any)] {
        f.sorted { a, b in ((a.value as? String)?.contains("/") == true ? 0 : 1, a.key) < ((b.value as? String)?.contains("/") == true ? 0 : 1, b.key) }
    }
    private func swap(_ h: EmulatorHost, _ m: Model) throws {
        let fitted = Self.inOrder(self.fitted ?? AppSettings.shared.fitted[m.id] ?? [:])
        try h.ask { s in
            h.setDriveFile(0, nil); h.setDriveFile(1, nil)
            _ = try s.command("set_machine", ["model": m.id])
            for (k, v) in fitted { _ = try? s.command("set_machine", [k: v]) }
        }
        model = m
        changedHardware()
    }
    private func changedHardware() {
        mediaNumber += 1
        hardwareNumber += 1
        debugger.changed(follow: true)
        InputCenter.shared.releaseKeys()
    }
    /// Fits or takes out an add-on, by the core's name for it.
    func fit(_ option: String, _ value: Any) {
        guard let h = host else { return }
        self.do {
            try h.ask { _ = try $0.command("set_machine", [option: value]) }
            if fitted != nil { fitted?[option] = value } else { AppSettings.shared.fit(model.id, option, value) }
            resume()
        }
        changedHardware()
    }

    func applyVolume() {
        let s = AppSettings.shared, on = !s.muted && (isFront || Fleet.shared.machines.filter(\.isOn).count == 1)
        guard let a = host?.audio else { return }
        // (A network has a lot of machines: only those that are heard have their sound on.)
        if network != nil, on, !a.started, !AppSettings.isSelfTest { a.start() }
        a.setVolume(on ? Float(s.volume) : 0)
    }

    private func tick() {
        guard let p = host?.published else { return }
        let l = paused ? [] : p.lights.subtracting([.loadingTape, .motor])
        if lights != l { lights = l }
        if hurrying != (p.hurrying && !paused) { hurrying = p.hurrying && !paused }
        let v = paused ? 0 : (p.speed * 20).rounded() / 20
        if speed != v { speed = v }
        // (An agent can change it, or a state from another.)
        if model != p.model { model = p.model; changedHardware() }
    }

    private func `do`(_ body: () throws -> Void) {
        do { try body() } catch { self.error = error.localizedDescription }
    }

    func say(_ s: String) {
        notice = s
        Task { try? await Task.sleep(for: .seconds(1.8)); if notice == s { notice = nil } }
    }

    // MARK: Tapes, discs and programs

    /// Opens a file, as a double-click or a drop does.
    func open(_ u: URL, resume: Bool = false) {
        if network == nil { Windows.openMachine(self) }
        self.do {
            if u.pathExtension.lowercased() == Self.stateType { try loadState(u); return }
            _ = try start(u)
            if resume, let r = newestState(u) { try loadState(r); say("Picked up where you left off") }
        }
    }

    /// Plays a game as the library has it: on its machine, and started its way.
    func play(_ g: Game, resume: Bool = false) {
        guard g.exists else { error = "“\(g.title)” isn’t where it was."; return }
        if network == nil { Windows.openMachine(self) }
        self.do {
            var more: [String: Any] = [:]
            if let m = g.model { more["model"] = m }
            switch g.start {
            case .auto: _ = try start(g.url, more: more)
            case .insert: _ = try start(g.url, run: false, more: more); program = g.url
            case .type(let t):
                // On and off again, then what's to be typed once it's listening.
                _ = try start(g.url, run: false, more: more)
                program = g.url
                try host?.ask { s in
                    _ = try s.command("reset")
                    _ = try s.command("type", ["text": String(repeating: "\u{1}", count: s.model.family == .ql ? 16 : 6) + t + (t.hasSuffix("\n") ? "" : "\n")])
                }
            }
            GameLibrary.shared.played(g.url, kind: g.kind)
            if resume, let r = newestState(g.url) { try loadState(r); say("Picked up where you left off") }
        }
    }

    /// Assembles it, and stops at its first instruction.
    func debug(_ u: URL) {
        Windows.openMachine(self)
        self.do { _ = try start(u, more: ["stopAtStart": true]) }
        Windows.open(.debugger)
    }

    /// What can't be written where it is has a copy that can.
    private func workingFile(_ u: URL) -> URL {
        let e = u.pathExtension.lowercased()
        if Self.driveTypes.contains(e), FileManager.default.isWritableFile(atPath: u.path), !u.path.hasPrefix(Bundle.main.bundlePath) { return u }
        return AppSettings.folder("Discs").appendingPathComponent(u.deletingPathExtension().lastPathComponent + "." + (Self.driveTypes.contains(e) ? e : model.family == .ql ? "mdv" : model.id == "plus3" ? "dsk" : "mdr"))
    }

    /// Puts a file in and (unless told not to) starts it. Says what it was.
    @discardableResult
    func start(_ u: URL, run: Bool = true, drive: Int = 0, more: [String: Any] = [:]) throws -> Any {
        let e = u.pathExtension.lowercased()
        guard e != Self.stateType else { try loadState(u); return ["kind": "state", "name": u.lastPathComponent] }
        guard FileManager.default.isReadableFile(atPath: u.path) else { throw SinclairError("“\(u.lastPathComponent)” can’t be read.") }
        if run { saveResume() }
        guard let h = switchOn() else { throw SinclairError(error ?? "The \(model.name) couldn’t start.") }
        // On the machine it's for, set up as the last of those was.
        let about = Self.look(u)
        let models = (about?["models"] as? [String] ?? []), wanted = more["model"] as? String ?? (models.isEmpty || models.contains(model.id) ? model.id : models[0])
        if wanted != model.id, let m = Model.named(wanted) {
            if !run, more["model"] == nil { throw SinclairError("That’s for the \(m.name).") }
            try swap(h, m)
            emptied()
        }
        // (A disc in a ZIP can't be written back to it.)
        let isDrive = Self.driveTypes.contains(e) || ["disc", "microdrive"].contains(about?["kind"] as? String ?? "")
        let file = isDrive ? workingFile(u) : u
        let from = file != u && FileManager.default.fileExists(atPath: file.path) ? file : u
        let a = more.merging(["path": from.path, "start": run, "drive": drive]) { x, _ in x }
        let (r, now) = try h.ask { s -> ([String: Any], Model) in
            let r = try s.command("open", a) as? [String: Any] ?? [:]
            if ["disc", "microdrive"].contains(r["kind"] as? String ?? "") { h.setDriveFile(drive, file) }
            return (r, s.model)
        }
        if now != model { emptied(); model = now; changedHardware() }
        switch r["kind"] as? String {
        case "tape": tape = Media(url: u, file: u)
        case "cartridge": cartridge = Media(url: u, file: u)
        case "disc", "microdrive":
            drives[drive] = Media(url: u, file: file)
            // The first time it's used, it's kept as it was, in case what's written to it is regretted.
            if file == u {
                let b = AppSettings.folder("Original Discs").appendingPathComponent(u.lastPathComponent)
                if !FileManager.default.fileExists(atPath: b.path) { try? FileManager.default.copyItem(at: u, to: b) }
            }
        default: break
        }
        if run {
            program = u
            GameLibrary.shared.played(u, kind: r["kind"] as? String ?? "")
            // (For stopping on entry, it's already where it's wanted.)
            if more["paused"] as? Bool != true { self.resume() }
        }
        if network == nil {
            AppSettings.shared.remember(u)
            if !AppSettings.isSelfTest { NSDocumentController.shared.noteNewRecentDocumentURL(u) }
        }
        InputCenter.shared.releaseKeys()
        mediaNumber += 1
        hardwareNumber += 1
        debugger.changed()
        return r
    }
    nonisolated static func look(_ u: URL) -> [String: Any]? { (try? Sinclair.command("look", ["path": u.path])) as? [String: Any] }

    /// Puts something in without starting it, for the next side or the save disc.
    func insert(_ u: URL, drive: Int = 0) {
        self.do { _ = try start(u, run: false, drive: drive); say("Put in \(GameLibrary.shared.title(for: u))") }
    }

    private static func choose(_ types: [String], _ message: String) -> URL? {
        let p = NSOpenPanel()
        p.allowedContentTypes = types.compactMap { UTType(filenameExtension: $0) }
        p.message = message
        return p.runModal() == .OK ? p.url : nil
    }
    /// The File menu's Open: in the machine in front, or a new one.
    static func openFile() { if let u = choose(mediaTypes + [stateType], "Choose a tape, disc, cartridge, snapshot or program") { Fleet.shared.current.open(u) } }
    func insertTape() { if let u = Self.choose(Self.tapeTypes + ["zip"], "Choose the tape to put in") { insert(u) } }
    func insertDrive(_ d: Int) { if let u = Self.choose(Self.driveTypes + ["zip"], "Choose what to put in \(driveName(d).lowercased())") { insert(u, drive: d) } }

    /// The other sides of a game that has several, beside this one.
    func otherSides(_ m: Media?) -> [URL] {
        guard let u = m?.url else { return [] }
        let name = { (u: URL) in u.deletingPathExtension().lastPathComponent.replacingOccurrences(of: #"(side|tape|part|disc|disk) ?([a-d]|\d)\b"#, with: "#", options: [.regularExpression, .caseInsensitive]) }
        guard name(u).contains("#") else { return [] }
        let l = (try? FileManager.default.contentsOfDirectory(at: u.deletingLastPathComponent(), includingPropertiesForKeys: nil)) ?? []
        return l.filter { $0.pathExtension.lowercased() == u.pathExtension.lowercased() && name($0) == name(u) }.sorted { $0.path < $1.path }
    }

    /// Works the tape deck: play, stop, rewind, seek…
    func deck(_ what: String, _ a: [String: Any] = [:]) {
        guard let h = switchOn() else { return }
        self.do {
            _ = try h.ask { try $0.command("tape", a.merging(["do": what]) { x, _ in x }) }
            if what == "eject" || what == "record" { tape = nil }
            mediaNumber += 1
        }
    }
    /// What's been recorded becomes a tape in a file.
    func saveRecording() {
        let p = NSSavePanel()
        let e = model.family == .spectrum ? "tzx" : model.id == "zx80" ? "o" : "p"
        p.allowedContentTypes = [UTType(filenameExtension: e)].compactMap(\.self)
        p.nameFieldStringValue = "My Tape.\(e)"
        guard p.runModal() == .OK, let u = p.url else { return }
        deck("finish", ["path": u.path])
        if error == nil { tape = Media(url: u, file: u) }
    }

    func eject(_ drive: Int) {
        guard let h = host else { return }
        self.do {
            _ = try h.ask { s in _ = try s.command("disc", ["drive": drive, "do": "eject"]); h.setDriveFile(drive, nil) }
            drives[drive] = nil
            mediaNumber += 1
        }
    }
    /// A new, formatted disc or cartridge, in a file.
    func newDisc(_ drive: Int) {
        let e = model.family == .ql ? "mdv" : model.id == "plus3" ? "dsk" : "mdr"
        let p = NSSavePanel()
        p.allowedContentTypes = [UTType(filenameExtension: e)].compactMap(\.self)
        p.nameFieldStringValue = "\(e == "dsk" ? "My Disc" : "My Cartridge").\(e)"
        p.message = "Where the new \(e == "dsk" ? "disc" : "cartridge")’s kept"
        guard p.runModal() == .OK, let u = p.url else { return }
        blank(u, drive)
    }
    func blank(_ u: URL, _ drive: Int) {
        guard let h = switchOn() else { return }
        self.do {
            try h.ask { s in
                _ = try s.command("disc", ["drive": drive, "do": "blank", "name": String(u.deletingPathExtension().lastPathComponent.prefix(10))])
                guard let d = s.driveImage(drive) else { throw SinclairError("The \(s.model.name) couldn’t make one.") }
                try d.write(to: u, options: .atomic)
                h.setDriveFile(drive, u)
            }
            drives[drive] = Media(url: u, file: u)
            mediaNumber += 1
            hardwareNumber += 1
            say("A new one’s in \(driveName(drive).lowercased())")
        }
    }

    func reset() { host?.send { _ = try? $0.command("reset") }; program = nil; resume(); say("Reset") }
    /// The button on a Multiface, or on a disc interface for its snapshots.
    func pressButton() { `do` { try host?.ask { _ = try $0.command("set_machine", ["button": true]) } } }
    func powerCycle() { host?.send { _ = try? $0.command("power_cycle") }; program = nil; resume(); say("Off and on again") }

    // MARK: Text

    /// Types what's on the clipboard.
    func paste() {
        guard let s = NSPasteboard.general.string(forType: .string), !s.isEmpty else { return }
        type(s)
    }
    func type(_ s: String) { host?.send { _ = try? $0.command("type", ["text": s]) } }
    func stopTyping() { host?.send { _ = try? $0.command("stop_typing") } }
    /// Copies the words on the screen.
    func copyText() {
        guard let h = host, let t = try? h.ask({ $0.object("screen_text")["text"] as? String ?? "" }) else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(t, forType: .string)
        say("Copied the text")
    }

    // MARK: Running

    func togglePause() { if paused { resume() } else { pause() } }
    func pause() { host?.isPaused = true; paused = true; debugger.changed() }
    func resume() {
        paused = false
        stopReason = nil
        host?.isPaused = false
        debugger.changed()
    }
    func toggleSpeed() { fullSpeed.toggle(); host?.isUnlimited = fullSpeed }
    /// Debuggers attached from outside, which show where it stopped themselves.
    static var debuggers = 0
    private func stopped(_ r: [String: Any], byAgent: Bool) {
        paused = true
        stopReason = r["text"] as? String ?? "Stopped"
        stopNumber += 1
        if r["kind"] as? String == "breakpoint", !byAgent, Self.debuggers == 0 {
            Fleet.shared.bring(self)
            Windows.open(.debugger)
        }
        debugger.changed(follow: true)
    }
    /// It was stopped or set going by someone else (an agent).
    func sync() {
        paused = host?.isPaused ?? false
        if !paused { stopReason = nil }
        mediaNumber += 1
        debugger.changed(follow: paused)
    }

    func background(_ away: Bool) {
        guard AppSettings.shared.pauseInBackground, isOn else { return }
        if away, !paused { pausedByBackground = true; pause() } else if !away, pausedByBackground { pausedByBackground = false; resume() }
    }

    func rewind(_ seconds: Double) {
        guard let h = host else { return }
        self.do { _ = try h.ask { try $0.command("rewind", ["seconds": seconds]) }; say("Back \(Int(seconds)) second\(seconds == 1 ? "" : "s")"); debugger.changed(follow: true) }
    }

    // MARK: States

    private static func key(_ u: URL?) -> String { u?.deletingPathExtension().lastPathComponent ?? "BASIC" }
    private static func resumeURL(_ u: URL) -> URL { AppSettings.folder.appendingPathComponent("States/\(key(u))/Resume.\(stateType)") }
    /// Where a game was left, or was last saved, whichever's later.
    private func newestState(_ u: URL) -> URL? { Self.newestState(u) }
    static func newestState(_ u: URL) -> URL? {
        let r = resumeURL(u), q = QuickSave.all(u).first
        guard let t = try? r.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate else { return q?.url }
        return q.map { $0.date > t ? $0.url : r } ?? r
    }
    static func hasResume(_ u: URL) -> Bool { newestState(u) != nil }

    private func saveResume() {
        guard let h = host, network == nil, let p = program else { return }
        let n = h.published
        guard Double(n.now) > n.hz * 15 else { return }
        _ = AppSettings.folder("States/\(Self.key(p))")
        try? saveState(Self.resumeURL(p))
    }

    func saveState(_ u: URL) throws {
        guard let h = host else { return }
        let state = try h.ask { $0.saveState() }
        let info: [String: Any] = ["program": program?.path ?? "", "tape": tape?.url.path ?? "", "drives": drives.map { $0?.url.path ?? "" }, "cartridge": cartridge?.url.path ?? "", "title": title, "model": model.id,
                                   "date": Date().timeIntervalSince1970, "picture": h.published.picture.television?.png?.base64EncodedString() ?? "", "size": state.count]
        // A line of JSON about it, then the state.
        var d = try JSONSerialization.data(withJSONObject: info)
        d.append(0x0A)
        d.append(try (state as NSData).compressed(using: .lz4) as Data)
        try d.write(to: u, options: .atomic)
    }

    func loadState(_ u: URL) throws {
        var d = try Data(contentsOf: u)
        guard d.first == UInt8(ascii: "{"), let nl = d.firstIndex(of: 0x0A) else { throw SinclairError("That isn’t a MacSpectrum state.") }
        let info = try JSONSerialization.jsonObject(with: d[..<nl]) as? [String: Any] ?? [:]
        d = try (Data(d[(nl + 1)...]) as NSData).decompressed(using: .lz4) as Data
        guard let h = switchOn() else { return }
        if let id = info["model"] as? String, id != model.id, let m = Model.named(id) { try swap(h, m); emptied() }
        // What was in it, if that isn't in now.
        let put = { [self] (p: String?, now: URL?, drive: Int) throws in
            guard let p, !p.isEmpty, p != now?.path else { return }
            guard FileManager.default.fileExists(atPath: p) else { throw SinclairError("This state needs “\((p as NSString).lastPathComponent)”, which isn’t where it was.") }
            _ = try start(URL(fileURLWithPath: p), run: false, drive: drive, more: ["model": model.id])
        }
        try put(info["cartridge"] as? String, cartridge?.url, 0)
        try put(info["tape"] as? String, tape?.url, 0)
        for (i, p) in (info["drives"] as? [String] ?? []).prefix(2).enumerated() { try put(p, drives[i]?.url, i) }
        let state = d
        try h.ask { try $0.loadState(state) }
        if let p = info["program"] as? String { program = p.isEmpty ? nil : URL(fileURLWithPath: p) }
        mediaNumber += 1
        hardwareNumber += 1
        debugger.changed(follow: true)
    }

    var quickSaves: [QuickSave] { QuickSave.all(program) }
    func quickSave() {
        self.do {
            let f = AppSettings.folder("States/\(Self.key(program))")
            try saveState(f.appendingPathComponent("Quick \(Int(Date().timeIntervalSince1970 * 1000)).\(Self.stateType)"))
            for old in quickSaves.dropFirst(5) { try? FileManager.default.removeItem(at: old.url) }
            say("Saved")
            mediaNumber += 1
        }
    }
    func quickLoad(_ q: QuickSave? = nil) {
        guard let q = q ?? quickSaves.first else { return say("Nothing’s been saved yet") }
        self.do { try loadState(q.url); say("Loaded") }
    }
    static func stateFolder(_ u: URL?) -> URL { AppSettings.folder.appendingPathComponent("States/\(key(u))") }
    /// As a state, or as a snapshot other emulators can read.
    func saveStateAs(snapshot: Bool = false) {
        guard let h = host else { return }
        let p = NSSavePanel()
        let e = !snapshot ? [Self.stateType] : model.family == .spectrum ? ["z80", "sna"] : model.id == "zx80" ? ["o"] : ["p"]
        p.allowedContentTypes = e.compactMap { UTType(filenameExtension: $0) }
        p.nameFieldStringValue = "\(title).\(e[0])"
        guard p.runModal() == .OK, let u = p.url else { return }
        self.do { if snapshot { _ = try h.ask { try $0.command("save_snapshot", ["path": u.path]) } } else { try saveState(u) } }
    }
    func loadStateFrom() { if let u = Self.choose([Self.stateType] + Self.snapshotTypes, "Choose a state or snapshot") { open(u) } }

    // MARK: Pictures and movies

    private func newFile(_ kind: String, _ ext: String) -> URL {
        let f = Date.now.formatted(.iso8601.year().month().day().time(includingFractionalSeconds: false).timeSeparator(.omitted)).replacingOccurrences(of: "T", with: " at ")
        let folder = AppSettings.isSelfTest ? AppSettings.folder : URL.picturesDirectory.appendingPathComponent("MacSpectrum")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.appendingPathComponent("\(title.replacingOccurrences(of: "/", with: "-")) \(kind) \(f).\(ext)")
    }
    func screenshot() {
        guard let png = host?.published.picture.television?.png else { return }
        let u = newFile("Screenshot", "png")
        self.do { try png.write(to: u); say("Saved to Pictures ▸ MacSpectrum") }
    }
    func copyScreenshot() {
        guard let i = host?.published.picture.television else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([NSImage(cgImage: i, size: .zero)])
        say("Copied")
    }
    func toggleRecording() {
        if let r = takeRecorder() {
            Task { do { try await r.finish(); say("Saved to Pictures ▸ MacSpectrum") } catch { self.error = error.localizedDescription } }
        } else if isOn {
            self.do { try startRecording(newFile("Movie", "mp4")) }
        }
    }
    func startRecording(_ u: URL) throws {
        guard let h = host else { return }
        if recorder != nil { throw SinclairError("There’s a movie being recorded already.") }
        let r = try VideoRecorder(url: u, shape: h.published.picture)
        (recorder, recording) = (r, u)
        h.setRecorder(r)
    }
    /// Stops recording: what's returned is to be finished.
    func takeRecorder() -> VideoRecorder? {
        defer { host?.setRecorder(nil); (recorder, recording) = (nil, nil) }
        return recorder
    }
}

/// One of a game's last five saves.
struct QuickSave: Identifiable {
    let url: URL, date: Date, image: NSImage?
    var id: URL { url }
    @MainActor private static var cache: [URL: NSImage] = [:]

    /// The newest first. (Those for BASIC, without a game, are together.)
    @MainActor static func all(_ program: URL?) -> [QuickSave] {
        let l = (try? FileManager.default.contentsOfDirectory(at: Machine.stateFolder(program), includingPropertiesForKeys: nil)) ?? []
        return l.compactMap { u -> QuickSave? in
            let n = u.deletingPathExtension().lastPathComponent
            guard n.hasPrefix("Quick "), let t = Double(n.dropFirst(6)) else { return nil }
            if cache[u] == nil { cache[u] = picture(u) }
            return QuickSave(url: u, date: Date(timeIntervalSince1970: t / 1000), image: cache[u])
        }.sorted { $0.date > $1.date }
    }
    static func picture(_ u: URL) -> NSImage? {
        guard let d = try? Data(contentsOf: u), let nl = d.firstIndex(of: 0x0A), let i = try? JSONSerialization.jsonObject(with: d[..<nl]) as? [String: Any],
              let p = (i["picture"] as? String).flatMap({ Data(base64Encoded: $0) }) else { return nil }
        return NSImage(data: p)
    }
}
