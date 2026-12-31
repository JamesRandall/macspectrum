import Foundation
import SinclairKit
#if os(macOS)
import QuartzCore
#endif

/// Runs a computer on a thread: its own, or one shared with the others on its
/// network. Everything else talks to it with `send` and `ask`, whose closures
/// run there between frames, and reads what it publishes under a lock.
final class EmulatorHost: @unchecked Sendable {
    struct Published {
        var picture = Picture()
        var model = Model.standard
        var now: UInt64 = 0
        var hz = 3_500_000.0
        var lights: Lights = []
        /// Three of the sound chip's channels and the beeper, 0 to 1.
        var levels: [Float] = [0, 0, 0, 0]
        /// Of real time, lately.
        var speed = 0.0
        /// Hurrying: a tape's loading, or something's being typed.
        var hurrying = false
        /// When the network was last busy.
        var networkAt = -100.0
    }

    let audio = AudioOutput()
    private let condition = NSCondition()
    private var commands: [(Sinclair) -> Void] = []
    private var state = Published()
    private var stopping = false
    private var paused = false
    private var unlimited = false
    private var fastTape = true
    private var input = Keys()
    private var agentInput: Keys?
    private var agentRun: (end: UInt64, done: ([String: Any]?) -> Void)?
    private var recorder: VideoRecorder?
    private var driveFiles: [URL?] = [nil, nil]
    /// How far the mouse has still to go, in its own steps.
    private var mouse = (x: 0, y: 0)
    private var ended = false
    /// Why the debugger stopped it, until it goes on.
    private var stopped: [String: Any]?

    /// Called on the emulation thread. The first has whether an agent was running it.
    var onStop: (([String: Any], Bool) -> Void)?
    var onDriveSaved: ((URL, Error?) -> Void)?
    /// Characters, and a ZX Printer's rows of dots.
    var onPrinted: (([UInt8], [UInt8]) -> Void)?

    // The rest is the emulation thread's own.
    private let s: Sinclair
    private var sound = [Int16](repeating: 0, count: 16384)
    private var writes: [UInt64] = [0, 0], writtenAt = [0.0, 0.0], unsaved = [false, false]
    private var printed: UInt64 = 0
    private var pressed = Keys()
    private var model = Model.standard
    private var shownAt = 0.0, hurryUntil = 0.0
    private var measured = (wall: 0.0, cycles: UInt64(0))

    init(_ s: Sinclair, sound: Bool = true, network: NetworkRunner? = nil) {
        self.s = s
        model = s.model
        measured = (CACurrentMediaTime(), s.now)
        publish(fresh: true)
        if let network { network.add(self) } else {
            let t = Thread { [self] in alone() }
            t.name = "MacSpectrum computer"
            t.stackSize = 4 << 20
            t.qualityOfService = .userInteractive
            t.start()
            if sound, !AppSettings.isSelfTest { audio.start() }
        }
    }

    // MARK: From other threads

    private func locked<T>(_ f: () -> T) -> T { condition.lock(); defer { condition.unlock() }; return f() }
    var published: Published { locked { state } }

    /// Says whether there's anybody to hear: not once it's been switched off.
    @discardableResult func send(_ body: @escaping (Sinclair) -> Void) -> Bool {
        locked {
            guard !ended else { return false }
            commands.append(body)
            condition.signal()
            return true
        }
    }
    private static let off = SinclairError("The computer’s been switched off.")
    /// Waits for the answer: not from the emulation thread.
    func ask<T>(_ body: @escaping (Sinclair) throws -> T) throws -> T {
        let done = DispatchSemaphore(value: 0)
        var r: Result<T, Error>!
        guard send({ s in r = Result { try body(s) }; done.signal() }) else { throw Self.off }
        done.wait()
        return try r.get()
    }
    func answer<T: Sendable>(_ body: @escaping @Sendable (Sinclair) throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { c in
            if !send({ s in c.resume(with: Result { try body(s) }) }) { c.resume(throwing: Self.off) }
        }
    }

    var isPaused: Bool {
        get { locked { paused } }
        set { locked { paused = newValue; if !newValue { stopped = nil }; condition.signal() } }
    }
    /// Whether it's stopped, and why if the debugger did it.
    var stop: (Bool, [String: Any]?) { locked { (paused, stopped) } }
    var isUnlimited: Bool { get { locked { unlimited } } set { locked { unlimited = newValue } } }
    /// Tapes load as fast as the Mac can manage.
    func setFastTape(_ on: Bool) { locked { fastTape = on } }
    func setInput(_ k: Keys) { locked { input = k } }
    func moveMouse(_ x: Int, _ y: Int) { locked { mouse.x += x; mouse.y += y } }
    func setRecorder(_ r: VideoRecorder?) { locked { recorder = r } }
    /// Where what's in each drive is kept: what's written to it is written there. (On the emulation thread, with the disc.)
    func setDriveFile(_ drive: Int, _ u: URL?) { locked { driveFiles[drive] = u } }

    func shutDown() {
        locked {
            stopping = true
            condition.signal()
            while !ended { condition.wait() }
        }
        audio.stop()
    }

    /// Runs for an agent: for so long, with its keys, whether or not it was paused; then as before.
    func advance(seconds: Double, input: Keys?) -> [String: Any]? {
        let done = DispatchSemaphore(value: 0)
        var why: [String: Any]?
        let sent = send { [self] s in
            locked {
                agentInput = input
                // (Its mouse moves are signed, right and down, and go in with the Mac's.)
                if let input { mouse.x += Int(Int8(bitPattern: input.mouseX)); mouse.y += Int(Int8(bitPattern: input.mouseY)) }
                agentRun = (s.now + UInt64(max(0, seconds) * s.hz), { why = $0; done.signal() })
            }
        }
        if sent { done.wait() }
        return why
    }
    /// Ends that early.
    func interrupt() { send { [self] s in locked { agentRun?.end = s.now } } }

    private func finishAgentRun(_ why: [String: Any]?) {
        let r = locked { let r = agentRun; agentRun = nil; agentInput = nil; return r }
        r?.done(why)
    }

    // MARK: The emulation thread

    /// Does what's been asked. False when that's to stop.
    func attend() -> Bool {
        let (todo, stop, still) = locked { let t = commands; commands.removeAll(); return (t, stopping, paused && agentRun == nil) }
        for c in todo {
            // (What's changed is saved before anything can take it out.)
            noteWrites()
            saveDrives()
            c(s)
            // (A different disc isn't a changed one.)
            for d in 0..<2 { writes[d] = min(writes[d], s.driveWrites(d)) }
        }
        if stop {
            noteWrites()
            saveDrives()
            // Whoever asked while it was finishing gets an answer; and after that, nobody can ask.
            while true {
                let late = locked { let t = commands; commands.removeAll(); if t.isEmpty { ended = true; condition.broadcast() }; return t }
                if late.isEmpty { finishAgentRun(nil); return false }
                for c in late { c(s) }
            }
        }
        if !todo.isEmpty {
            model = s.model
            if still { publish(fresh: true) }
        }
        // (What's been written is safe even if it's never resumed.)
        if still { saveDrives() }
        return true
    }
    var isStill: Bool { locked { paused && agentRun == nil } }

    /// Before a frame: the keys and mouse.
    func setKeys() {
        var want = locked { () -> Keys in
            var k = agentInput ?? input
            // The programs that read a mouse take its counters' difference as signed, so not too far at once.
            let (x, y) = (min(48, max(-48, mouse.x)), min(48, max(-48, mouse.y)))
            mouse.x -= x; mouse.y -= y
            k.mouseX = pressed.mouseX &+ UInt8(truncatingIfNeeded: x)
            k.mouseY = pressed.mouseY &+ UInt8(truncatingIfNeeded: y)
            return k
        }
        // A shift goes down a frame before the key it's for, or the computer might look between the two.
        let new = Self.shifts[model.family]!.filter { want.rows[Int($0 >> 4)] & 1 << ($0 & 7) != 0 && pressed.rows[Int($0 >> 4)] & 1 << ($0 & 7) == 0 }
        if !new.isEmpty {
            want.rows.replaceSubrange(0..<8, with: [UInt8](repeating: 0, count: 8))
            for c in Self.shifts[model.family]! where new.contains(c) || pressed.rows[Int(c >> 4)] & 1 << (c & 7) != 0 { want.press(c) }
        }
        pressed = want
        s.input(want)
    }
    private static let shifts: [Family: [UInt8]] = [.spectrum: [0x00, 0x71], .zx81: [0x00], .ql: [0x70, 0x71, 0x72]]

    /// After one: its picture, sound, printing and discs. True if there's no waiting for the clock.
    func ran(_ why: Sinclair.Stop) -> Bool {
        let (run, recorder, limitless, hurryTapes) = locked { (agentRun, self.recorder, unlimited, fastTape) }
        let t = CACurrentMediaTime()
        let lights = s.lights
        if lights.contains(.typing) || hurryTapes && lights.contains(.loadingTape) { hurryUntil = t + 0.05 }
        // (Not while a key's held: a tap would last long enough there to repeat.)
        let noKeys = pressed.rows.allSatisfy { $0 == 0 }
        let hurrying = t < hurryUntil && recorder == nil && noKeys
        let fast = limitless || hurrying

        let n = s.takeAudio(&sound)
        if n > 0 {
            sound.withUnsafeBufferPointer { b in
                let b = UnsafeBufferPointer(rebasing: b[0..<n])
                if !fast { audio.push(b) }
                recorder?.add(sound: b)
            }
        }
        // (Flat out, there's no need to show every frame.)
        let show = why != .ran && (!fast || t - shownAt > 1 / 60.0) || why == .debugger
        if show { shownAt = t }
        publish(fresh: show, lights: lights, hurrying: hurrying)
        if why == .frame, let recorder { recorder.add(s.picture(), at: Double(s.now) / s.hz) }

        noteWrites()
        if (0..<2).contains(where: { unsaved[$0] && t - writtenAt[$0] > 1 }) { saveDrives() }
        let total = s.printed
        if total != printed {
            let r = s.object("printer", ["since": total < printed ? 0 : printed])
            printed = total
            onPrinted?(bytes(r["hex"]), bytes(r["dots"]))
        }
        if t - measured.wall > 0.5 {
            let speed = s.now > measured.cycles ? Double(s.now - measured.cycles) / s.hz / (t - measured.wall) : 1
            locked { state.speed = speed }
            measured = (t, s.now)
        }

        if why == .debugger {
            let reason = s.object("stop_reason")
            locked { paused = true; stopped = reason }
            if run != nil { finishAgentRun(reason) }
            onStop?(reason, run != nil)
        } else if let run, s.now >= run.end { finishAgentRun(nil) }
        return fast
    }

    /// Everything, for a computer that isn't on a network.
    private func alone() {
        var due = CACurrentMediaTime()
        while true {
            condition.lock()
            while commands.isEmpty, !stopping, paused, agentRun == nil { condition.wait(); due = CACurrentMediaTime() }
            condition.unlock()
            guard attend() else { return }
            if isStill { continue }
            setKeys()
            let before = s.now, end = locked { agentRun?.end }
            let left = end.map { $0 > before ? $0 - before : 1 } ?? .max
            let fast = ran(s.run(cycles: min(s.frameCycles, left)))
            // Keeping time: by the clock, leaning on how much sound is waiting.
            if fast || s.now < before { due = CACurrentMediaTime(); continue }
            var step = Double(s.now - before) / s.hz
            if audio.started { step *= 1 + min(0.01, max(-0.01, (audio.waiting - 0.07) * 0.2)) }
            due += step
            let wait = due - CACurrentMediaTime()
            if wait > 0.0005 { Thread.sleep(forTimeInterval: wait) } else if wait < -0.25 { due = CACurrentMediaTime() }
        }
    }

    private func noteWrites() {
        for d in 0..<2 {
            let w = s.driveWrites(d)
            if w > writes[d] { writtenAt[d] = CACurrentMediaTime(); unsaved[d] = true }
            writes[d] = w
        }
    }
    private func saveDrives() {
        for d in 0..<2 where unsaved[d] {
            unsaved[d] = false
            save(s, d)
        }
    }
    private func save(_ s: Sinclair, _ d: Int) {
        guard let u = locked({ driveFiles[d] }), let data = s.driveImage(d) else { return }
        do { try data.write(to: u, options: .atomic); onDriveSaved?(u, nil) } catch { onDriveSaved?(u, error) }
    }

    // MARK: What agents do to discs

    /// Where the discs were kept when each snapshot was taken. (Only used on the emulation thread.)
    private var filesThen: [String: [URL?]] = [:]
    /// A drive as the core has it, from 0.
    static func drive(_ v: Any?) -> Int { (v as? String)?.uppercased() == "B" ? 1 : max(0, v as? Int ?? 0) }
    /// What's been written to a disc in the last moment, before something else goes in. (On the emulation thread.)
    func keep(_ s: Sinclair, _ d: Int) { if s.driveWrites(d) > 0 { save(s, d) } }
    /// An agent's command. If it leaves something else in a drive, the file that was there isn't its to write to:
    /// that's somebody's disc. Says which drives those were.
    func command(_ name: String, _ a: [String: Any]) throws -> (result: Any, gone: [Int]) {
        try ask { [self] s in
            let now = locked { driveFiles }, snapshot = a["name"] as? String ?? "snapshot"
            var gone: [Int] = switch (name, a["do"] as? String) {
            case ("disc", "eject"), ("disc", "blank"): [Self.drive(a["drive"])]
            // (The discs are put back as they were, which may not be the ones that are in.)
            case ("restore", _): filesThen[snapshot].map { then in now.indices.filter { d in then[d] != now[d] } } ?? []
            default: []
            }
            gone = gone.filter { now.indices.contains($0) && now[$0] != nil }
            for d in gone { keep(s, d) }
            let r = try s.command(name, a)
            if name == "keep" { filesThen[snapshot] = now }
            for d in gone { setDriveFile(d, nil) }
            return (r, gone)
        }
    }

    private func publish(fresh: Bool, lights: Lights? = nil, hurrying: Bool = false) {
        let p = fresh ? s.picture() : nil, l = s.levels()
        locked {
            if let p { state.picture = p }
            state.model = model
            (state.now, state.hz) = (s.now, s.hz)
            if let lights {
                state.lights = lights
                if lights.contains(.network) { state.networkAt = CACurrentMediaTime() }
            }
            state.levels = zip(l, state.levels).map { max($0, $1 * 0.85) }
            state.hurrying = hurrying
        }
    }

    fileprivate var computer: Sinclair { s }
}

/// Runs a network's computers together, on one thread and one wire.
final class NetworkRunner: @unchecked Sendable {
    private let lock = NSLock()
    private var hosts: [EmulatorHost] = []
    private var over = false

    init() {
        let t = Thread { [self] in loop() }
        t.name = "MacSpectrum network"
        t.stackSize = 4 << 20
        t.qualityOfService = .userInteractive
        t.start()
    }
    func add(_ h: EmulatorHost) { lock.withLock { hosts.append(h) } }
    /// Once each of its computers has been shut down.
    func end() { lock.withLock { over = true } }

    private func loop() {
        var due = CACurrentMediaTime()
        while true {
            let (all, done) = lock.withLock { (hosts, over) }
            if done, all.isEmpty { return }
            for h in all where !h.attend() { lock.withLock { hosts.removeAll { $0 === h } } }
            let going = lock.withLock { hosts }.filter { !$0.isStill }
            if going.isEmpty {
                Thread.sleep(forTimeInterval: 0.01)
                due = CACurrentMediaTime()
                continue
            }
            for h in going { h.setKeys() }
            let stops = Sinclair.run(going.map(\.computer), seconds: 0.02)
            var fast = false
            for (h, why) in zip(going, stops) where h.ran(why) { fast = true }
            if fast { due = CACurrentMediaTime(); continue }
            due += 0.02
            let wait = due - CACurrentMediaTime()
            if wait > 0.0005 { Thread.sleep(forTimeInterval: wait) } else if wait < -0.25 { due = CACurrentMediaTime() }
        }
    }
}

/// The core's hex, as bytes.
func bytes(_ hex: Any?) -> [UInt8] {
    let d = (hex as? String ?? "").utf8.map { $0 > 57 ? ($0 | 32) - 87 : $0 - 48 }
    return stride(from: 0, to: d.count & ~1, by: 2).map { d[$0] << 4 | d[$0 + 1] }
}
