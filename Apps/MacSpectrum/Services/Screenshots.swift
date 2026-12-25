#if DEBUG
import AppKit
import SinclairKit
import SwiftUI

/// The README's pictures: scripts/screenshots.sh runs this, in a debug build.
/// It's a self-test that sets scenes, not checks, and its windows are real
/// ones, behind the desktop. An app can photograph its own without asking.
@MainActor
enum Screenshots {
    static let isOn = ProcessInfo.processInfo.environment["MACSPECTRUM_SCREENSHOTS"] != nil

    private static func wait(_ s: Double) async { try? await Task.sleep(for: .seconds(s)) }
    private static func until(_ what: String, _ s: Double, _ f: () -> Bool) async {
        let end = Date().addingTimeInterval(s)
        while Date() < end { if f() { return }; await wait(0.05) }
        fail("never happened: \(what)")
    }
    private static func fail(_ s: String) { FileHandle.standardError.write(Data("\(s)\n".utf8)); failed = true }
    private static var failed = false

    // MARK: Windows

    private static func hide(_ w: NSWindow) {
        w.level = NSWindow.Level(Int(CGWindowLevelForKey(.desktopWindow)) - 1)
        w.ignoresMouseEvents = true
    }
    private static func window(_ id: Windows.ID) -> NSWindow? {
        NSApp.windows.last { $0.identifier?.rawValue.hasPrefix(id.rawValue) == true && $0.isVisible }
    }
    private static func shoot(_ w: NSWindow?, _ name: String) {
        // (Swift no longer lists this, as ScreenCaptureKit does it for other apps' windows. That asks first, even for one's own.)
        typealias Capture = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
        guard let w, let f = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage"),
              // This window alone; without its shadow, at its full resolution.
              let i = unsafeBitCast(f, to: Capture.self)(.null, 1 << 3, UInt32(w.windowNumber), 1 << 0 | 1 << 3)?.takeRetainedValue(),
              let d = NSBitmapImageRep(cgImage: i).representation(using: .png, properties: [:]) else { return fail("no picture: \(name)") }
        try? d.write(to: AppSettings.selfTestFolder!.appendingPathComponent("\(name).png"))
    }
    private static func size(_ id: Windows.ID, _ w: Double, _ h: Double) { window(id)?.setContentSize(CGSize(width: w, height: h)) }

    static func start() {
        for w in NSApp.windows { hide(w) }
        for n in [NSWindow.didBecomeKeyNotification, NSWindow.didUpdateNotification, NSWindow.didChangeOcclusionStateNotification] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { n in MainActor.assumeIsolated { if let w = n.object as? NSWindow, !w.ignoresMouseEvents { hide(w) } } }
        }
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in MainActor.assumeIsolated { NSApp.deactivate() } }
        Task { await wait(110); fail("took too long"); exit(1) }
        Task { await run(); exit(failed ? 1 : 0) }
    }

    // MARK: Scenes

    private static func program(_ name: String) -> URL { AppSettings.resource("programs/\(name)")! }

    private static func run() async {
        await wait(2.5)
        shoot(window(.welcome), "welcome")
        Windows.close(.welcome)

        // Adder, some way into a game.
        let adder = Fleet.shared.new(model: "48k")
        adder.open(program("Adder.asm"))
        await wait(4)
        // (Typing waits for BASIC to listen, which it isn't.)
        InputCenter.shared.keyDown(49, characters: " ", plain: " "); await wait(0.2)
        InputCenter.shared.keyUp(49); await wait(0.3)
        let player = Task { while !Task.isCancelled { steer(adder); await wait(0.02) } }
        // The others get going meanwhile.
        for (file, model, name) in [("Garden.bas", "ql", "ql"), ("Rainbow.asm", "48k", "rainbow")] {
            let m = Fleet.shared.new(model: model)
            m.open(program(file))
            m.toggleSpeed(); await wait(0.5)
            // (The garden's last plant is on the right. Then it's a new garden.)
            if model == "ql" { await until("five plants", 20) { grown(m) } }
            m.toggleSpeed()
            await wait(0.7)
            shoot(window(.console), name)
            Fleet.shared.close(m)
        }
        Fleet.shared.bring(adder)
        let played = Task {
            await until("a good score", 60) { value(adder, "w[score]") >= 130 }
            shoot(window(.console), "adder")
            // (Until the debugger's ready for it.)
            adder.pause()
        }

        // A lesson, sent to three pupils.
        Windows.open(.network); await wait(0.5)
        size(.network, 1400, 820)
        NetworkSession.shared.begin(NetworkTemplate.all[1])
        await wait(36)
        NetworkSession.shared.selected = NetworkSession.shared.stations[1].id
        await wait(0.5)
        shoot(window(.network), "network")
        NetworkSession.shared.end()
        Windows.close(.network)
        await played.value
        Fleet.shared.bring(adder)

        // Stopped as it eats an apple, with its source's names.
        let d = adder.debugger
        Windows.open(.debugger); await wait(0.5)
        size(.debugger, 1180, 860)
        d.run("profile", ["on": true])
        d.run("add_breakpoint", ["address": value(adder, "crash")])
        d.run("add_breakpoint", ["address": value(adder, "eat")])
        await wait(0.3)
        adder.resume()
        await until("a breakpoint", 20) { adder.stopReason != nil }
        player.cancel()
        d.memoryTop = 0x5800
        await wait(1)
        shoot(window(.debugger), "debugger")

        // BASIC, part of the way through a drawing.
        let pen = Fleet.shared.new(model: "48k")
        pen.open(program("Harmonograph.bas"))
        pen.toggleSpeed(); await wait(0.25); pen.toggleSpeed(); await wait(1)
        pen.debugger.showsBasic = true
        await wait(0.5)
        pen.debugger.step("basic")
        await until("a step", 5) { pen.paused }
        await wait(1)
        shoot(window(.debugger), "debugger-basic")
        Windows.close(.debugger)
        Fleet.shared.close(pen)

        Fleet.shared.bring(adder)
        Windows.open(.keyboard); await wait(0.8)
        shoot(window(.keyboard), "keyboard")
        let library = NSWindow(contentViewController: NSHostingController(rootView: GameLibraryView(shelf: .included)))
        library.title = "Game Library"
        library.setContentSize(CGSize(width: 980, height: 640))
        hide(library)
        library.orderFront(nil); await wait(1)
        shoot(library, "library")
    }

    private static func grown(_ m: Machine) -> Bool {
        guard let p = m.host?.published.picture, p.width > 0 else { return false }
        // Its flowers, well above the ground.
        return (p.height * 45 / 100..<p.height * 60 / 100).contains { y in
            p.pixels[(y * p.width + p.width * 84 / 100)..<((y + 1) * p.width)].contains { $0 & 0xFFFFFF != 0 }
        }
    }

    // MARK: Playing Adder

    private static func value(_ m: Machine, _ e: String) -> Int {
        m.host.flatMap { h in try? h.ask { $0.object("evaluate", ["expression": e])["value"] as? Int } } ?? 0
    }
    /// The shortest way to the apple, or failing that wherever there's room.
    private static func steer(_ m: Machine) {
        guard !m.paused, let h = m.host else { return }
        let head = value(m, "w[w[front]]") - 0x5800, step = value(m, "step")
        guard (0..<768).contains(head), let map = try? h.ask({ $0.peek(0x5800, 768) }) else { return }
        let ways = [1, 32, -1, -32]
        func open(_ i: Int) -> Bool { (0..<768).contains(i) && (map[i] == 0x20 || map[i] == 0x50) }
        var best: (way: Int, room: Int)?
        var seen = Set([head]), queue: [(at: Int, way: Int)] = []
        for w in ways where open(head + w) { seen.insert(head + w); queue.append((head + w, w)) }
        var n = 0
        while n < queue.count {
            let q = queue[n]; n += 1
            if map[q.at] == 0x50 { best = (q.way, 0); break }
            for w in ways where open(q.at + w) && seen.insert(q.at + w).inserted { queue.append((q.at + w, q.way)) }
        }
        guard let way = best?.way ?? queue.first?.way else { return }
        try? h.ask { _ = try $0.command("poke", ["address": step, "value": way & 0xFFFF, "size": 2]) }
    }
}
#endif
