import AppKit
import SinclairKit
import SwiftUI

/// With MACSPECTRUM_SELFTEST set to a folder, the app goes through its own
/// windows, saves a picture of each there, writes results.txt, and quits.
/// Its settings and files are its own. Its windows are there,
/// but can't be seen or clicked, so it can be left to it.
@MainActor
enum SelfTest {
    private static var lines: [String] = []
    private static var folder: URL { AppSettings.selfTestFolder! }

    private static func check(_ what: String, _ ok: Bool, _ detail: String = "") {
        lines.append("\(ok ? "pass" : "FAIL")  \(what)\(detail.isEmpty ? "" : "  (\(detail))")")
        try? lines.joined(separator: "\n").write(to: folder.appendingPathComponent("results.txt"), atomically: true, encoding: .utf8)
    }
    private static func wait(_ s: Double) async { try? await Task.sleep(for: .seconds(s)) }
    private static func until(_ s: Double, _ f: () -> Bool) async -> Bool {
        let end = Date().addingTimeInterval(s)
        while Date() < end { if f() { return true }; await wait(0.05) }
        return f()
    }
    private static func screen(_ m: Machine? = nil) -> String { (try? (m ?? Fleet.shared.front).host?.ask { $0.screenText }) ?? "" }

    private static func shoot(_ id: Windows.ID, _ name: String? = nil) {
        guard let w = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix(id.rawValue) == true && $0.isVisible && (id != .console || $0.contentView.map { televisions(in: $0).contains { $0.machine === Fleet.shared.front } } == true) }), let v = w.contentView?.superview ?? w.contentView,
              let r = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return check("window \(id.rawValue)", false) }
        v.cacheDisplay(in: v.bounds, to: r)
        // Metal's picture isn't in that, so it's drawn again where it goes.
        for tv in televisions(in: v) {
            guard let i = tv.machine?.renderer?.image(width: Int(tv.bounds.width * 2), height: Int(tv.bounds.height * 2)) else { continue }
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: r)
            var f = tv.convert(tv.safeAreaRect, to: v)
            if v.isFlipped { f.origin.y = v.bounds.height - f.maxY }
            NSGraphicsContext.current?.cgContext.draw(i, in: f)
            NSGraphicsContext.restoreGraphicsState()
        }
        try? r.representation(using: .png, properties: [:])?.write(to: folder.appendingPathComponent("\(name ?? id.rawValue).png"))
        check("window \(name ?? id.rawValue)", true, "\(Int(w.frame.width))x\(Int(w.frame.height))")
    }
    private static func televisions(in v: NSView) -> [ScreenMTKView] {
        (v as? ScreenMTKView).map { [$0] } ?? v.subviews.flatMap { televisions(in: $0) }
    }
    /// Out of the user's way: there, and drawn, but invisible.
    private static func hide(_ w: NSWindow) { w.alphaValue = 0; w.ignoresMouseEvents = true }

    /// A view that's not in a window of the app's own just now.
    private static func shoot(_ view: some View, _ name: String, _ width: Double, _ height: Double) async {
        let w = NSWindow(contentRect: CGRect(x: 0, y: 0, width: width, height: height), styleMask: [.titled], backing: .buffered, defer: false)
        w.isReleasedWhenClosed = false
        w.contentView = NSHostingView(rootView: view.frame(width: width, height: height).background(Color(nsColor: .windowBackgroundColor)))
        hide(w)
        w.orderFront(nil)
        await wait(0.4)
        if let v = w.contentView, let r = v.bitmapImageRepForCachingDisplay(in: v.bounds) {
            v.cacheDisplay(in: v.bounds, to: r)
            try? r.representation(using: .png, properties: [:])?.write(to: folder.appendingPathComponent("\(name).png"))
        }
        w.close()
    }

    private static func strike(_ code: UInt16, _ character: Int, shift: Bool = false, in id: Windows.ID) {
        guard let w = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix(id.rawValue) == true && $0.isVisible }) else { return check("there's a window for the key", false, id.rawValue) }
        if !w.isKeyWindow { w.makeKeyAndOrderFront(nil) }
        let c = String(UnicodeScalar(UInt32(character))!)
        if let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: shift ? [.function, .shift] : .function, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: code) { NSApp.postEvent(e, atStart: false) }
    }

    /// With MACSPECTRUM_SELFTEST_KEYS set, it comes to the front for a moment to try the debugger's keys. Otherwise it never takes the keyboard.
    private static var takingKeys = false

    static func start() {
        for w in NSApp.windows { hide(w) }
        for n in [NSWindow.didBecomeKeyNotification, NSWindow.didUpdateNotification, NSWindow.didChangeOcclusionStateNotification] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { n in MainActor.assumeIsolated { if let w = n.object as? NSWindow, w.alphaValue > 0 { hide(w) } } }
        }
        // (macOS can pick it when something else quits. It gives the keyboard straight back.)
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in MainActor.assumeIsolated { if !takingKeys { NSApp.deactivate() } } }
        // Whatever happens, it isn't left running.
        Task { await wait(100); check("finished in time", false); exit(1) }
        Task {
            await run()
            check("finished", true)
            NSApp.terminate(nil)
        }
    }

    private static func run() async {
        await wait(1.5)
        check("opens", NSApp.windows.contains { $0.isVisible })
        shoot(.welcome)

        // BASIC, typed as a person would.
        let m = Fleet.shared.new(model: "48k")
        check("switched on", await until(3) { m.isOn }, m.error ?? "")
        guard let h = m.host else { return }
        check("gets to BASIC", await until(6) { screen().contains("1982 Sinclair") }, screen().trimmingCharacters(in: .whitespacesAndNewlines))
        check("at the right speed", await until(3) { abs(h.published.speed - 1) < 0.05 }, "\(h.published.speed)")
        let keys = InputCenter.shared
        func press(_ code: UInt16, _ s: String) async { keys.keyDown(code, characters: s, plain: s); await wait(0.09); keys.keyUp(code); await wait(0.09) }
        await press(35, "p")
        for c in "\"Hi*\"" { await press(200, String(c)) }
        await press(36, "\r")
        check("the keyboard types", await until(2) { screen().split(separator: "\n").contains { $0.trimmingCharacters(in: .whitespaces) == "Hi*" } }, String(screen().suffix(60)))
        AppSettings.shared.keyboardJoystick = true
        keys.keyDown(126, characters: nil, plain: nil)
        check("the keyboard's joystick", keys.pressed.rows != Keys().rows)
        keys.releaseKeys()
        AppSettings.shared.keyboardJoystick = false

        let program = "10 BORDER 1: PAPER 1: INK 7: CLS\n20 FOR i=0 TO 7: PAPER i: INK 9: PRINT \"MacSpectrum \";i: NEXT i\n30 LET a$=\"done\": LET n=42: PAPER 1: INK 7: PRINT a$\n"
        do { try h.ask { _ = try $0.command("set_listing", ["text": program, "run": true]) } } catch { check("puts a program in", false, error.localizedDescription) }
        check("runs a program", await until(8) { screen().contains("done") }, String(screen().suffix(80)))
        shoot(.console)
        AppSettings.shared.monitor = .green; await wait(0.3); shoot(.console, "green")
        AppSettings.shared.monitor = .colour

        // A tape of its own.
        let tape = folder.appendingPathComponent("My Tape.tzx")
        m.deck("record")
        m.type("SAVE \"mine\" LINE 10\n")
        await wait(1.5)
        m.type("\n")
        m.toggleSpeed()
        check("saves to tape", await until(12) { screen().contains("0 OK, 0:1") }, String(screen().suffix(60)))
        m.toggleSpeed()
        m.deck("finish", ["path": tape.path])
        check("no error with the tape", m.error == nil, m.error ?? "")
        m.error = nil
        m.open(tape)
        check("loads a tape", await until(15) { screen().contains("done") }, String(screen().suffix(60)))
        check("the library has it", GameLibrary.shared.games.contains { $0.path == tape.path && $0.kind == "tape" })
        Windows.open(.tape); await wait(0.8); shoot(.tape)

        // States, time and a movie.
        m.toggleSpeed(); await wait(1)
        check("full speed is faster", h.published.speed > 5, "\(h.published.speed)")
        m.toggleSpeed()
        m.pause()
        await wait(0.1)
        let at = h.published.now
        await wait(0.2)
        check("pauses", h.published.now == at)
        m.quickSave()
        check("saves a state", m.quickSaves.count == 1, m.error ?? "")
        m.resume(); await wait(0.6); m.pause()
        m.quickLoad()
        await wait(0.2)
        check("loads a state", h.published.now == at, "\(h.published.now) and \(at)")
        m.resume(); await wait(1.5)
        let before = h.published.now
        m.rewind(1)
        await wait(0.05)
        check("rewinds", h.published.now < before)
        m.toggleRecording()
        await wait(1)
        let movie = m.recording
        m.toggleRecording()
        await wait(1)
        let size = movie.flatMap { try? FileManager.default.attributesOfItem(atPath: $0.path)[.size] as? Int } ?? 0
        check("records a movie", size > 3_000, "\(size) bytes")

        // The debugger, on BASIC and on the ROM.
        try? h.ask { _ = try $0.command("set_listing", ["text": "10 LET n=0: LET a$=\"text\"\n20 LET n=n+1\n30 OUT 254,n-8*INT (n/8)\n40 GO TO 20\n", "run": true]) }
        Windows.open(.debugger); await wait(1)
        let d = m.debugger
        d.run("add_breakpoint", ["kind": "out", "address": "$FE", "length": "$FF"])
        check("stops at a breakpoint", await until(3) { m.paused && d.lines.contains { $0.current } }, m.stopReason ?? "")
        let pc = d.pc
        d.step("into")
        check("steps", await until(2) { m.paused && d.pc != pc }, hex4(d.pc))
        let next = d.pc
        await wait(0.2)
        d.goBack("back")
        check("steps back", await until(2) { d.pc == pc }, "\(hex4(d.pc)) and \(hex4(pc))")
        await wait(0.3)
        // By their keys, which only differ by Shift.
        if ProcessInfo.processInfo.environment["MACSPECTRUM_SELFTEST_KEYS"] != nil {
            takingKeys = true
            NSApp.setActivationPolicy(.regular)
            await wait(0.3)
            NSApp.activate(ignoringOtherApps: true)
            await wait(0.5)
            strike(98, NSF7FunctionKey, in: .debugger)
            check("F7 steps into", await until(2) { m.paused && d.pc == next }, "\(hex4(d.pc)) and \(hex4(next)), \(NSApp.isActive ? "in front" : "not in front")")
            await wait(0.3)
            strike(98, NSF7FunctionKey, shift: true, in: .debugger)
            check("and ⇧F7 back", await until(2) { m.paused && d.pc == pc }, "\(hex4(d.pc)) and \(hex4(pc))")
            await wait(0.3)
            let then = m.host?.published.now ?? 0
            strike(101, NSF9FunctionKey, in: .debugger)
            check("F9 runs to the next frame", await until(2) { m.paused && m.host?.published.now ?? 0 > then })
            takingKeys = false
            NSApp.setActivationPolicy(.accessory)
            NSApp.deactivate()
        }
        await wait(0.4)
        shoot(.debugger)
        d.run("delete_breakpoint", ["all": true])
        d.showsBasic = true
        d.step("basic")
        check("steps BASIC", await until(3) { m.paused && d.basicLine > 0 }, "\(d.basicLine) \(d.error ?? "")")
        await wait(0.6)
        check("has the variables", d.variables.contains { $0.name.hasPrefix("n") }, "\(d.variables.map(\.name))")
        shoot(.debugger, "debugger-basic")
        // (It showed memory that wasn't there any more, and crashed.)
        if let w = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix(Windows.ID.debugger.rawValue) == true && $0.isVisible }) {
            let was = w.frame.size
            for h in [1000.0, 620, 900, 600] { w.setContentSize(CGSize(width: was.width, height: h)); await wait(0.3) }
            w.setFrame(CGRect(origin: w.frame.origin, size: was), display: true)
            check("the debugger can be resized", d.memory.count == d.memoryRows * 16, "\(d.memory.count) bytes, \(d.memoryRows) rows")
        }
        check("no debugger errors", d.error == nil, d.error ?? "")
        d.showsBasic = false
        Windows.open(.graphics); await wait(0.8); shoot(.graphics)
        Windows.close(.graphics); Windows.close(.debugger)
        m.resume()

        // A Kempston mouse: to the right and down. (Its Y counts up the screen.)
        m.fit("mouse", true)
        try? h.ask { _ = try $0.command("set_listing", ["text": "10 PRINT AT 0,0;IN 64479;\" \";IN 65503;\"   \": GO TO 10\n", "run": true]) }
        let mouse = { screen().split(separator: "\n").first.map { $0.split(separator: " ").compactMap { Int($0) } } ?? [] }
        _ = await until(3) { mouse().count == 2 }
        let was = mouse()
        h.moveMouse(20, 10); await wait(0.4)
        let now = mouse()
        check("the mouse moves", was.count == 2 && now.count == 2 && (now[0] - was[0]) & 255 == 20 && (was[1] - now[1]) & 255 == 10, "\(was) \(now)")

        // Printing: a ZX Printer, and what's on it.
        m.fit("zxprinter", true)
        check("fits a printer", m.error == nil, m.error ?? "")
        try? h.ask { _ = try $0.command("set_listing", ["text": "10 FOR i=1 TO 9: LPRINT \"Printed by a Spectrum \";i: NEXT i\n20 PLOT 20,60: DRAW 200,0: DRAW -100,90: DRAW -100,-90: COPY\n", "run": true]) }
        check("prints", await until(8) { PrintCentre.shared.dots.count >= 32 * 200 }, "\(PrintCentre.shared.dots.count / 32) rows")
        Windows.open(.printer); await wait(0.6); shoot(.printer)
        check("prints to a PDF", PrintCentre.shared.pdf.count > 1000)

        // Drives.
        for (model, ext, option) in [("plus3", "dsk", ""), ("48k", "mdr", "if1")] {
            let u = folder.appendingPathComponent("My \(ext).\(ext)"), x = Fleet.shared.new(model: model)
            if !option.isEmpty { x.fit(option, true) }
            x.toggleSpeed(); await wait(0.8)
            x.blank(u, 0)
            let save = ext == "dsk" ? "10 SAVE \"a:ondisc\"\n20 PRINT \"saved\"\n" : "10 SAVE *\"m\";1;\"ondisc\"\n20 PRINT \"saved\"\n"
            do { try x.host?.ask { _ = try $0.command("set_listing", ["text": save, "run": true, "restart": true]) } } catch { check("\(ext) program", false, error.localizedDescription) }
            check("\(ext): saves", await until(8) { screen(x).contains("saved") }, String(screen(x).suffix(80)))
            await wait(1)
            let l = (try? Sinclair.command("look", ["path": u.path])) as? JSON
            check("\(ext): it's in the file", (l?["files"] as? [JSON])?.contains { ($0["name"] as? String)?.lowercased().hasPrefix("ondisc") == true } == true, "\(l?["files"] ?? "") \(x.error ?? "")")
            Windows.open(.drives); await wait(0.9); shoot(.drives, "drives-\(ext)")
            Fleet.shared.close(x)
        }

        // One of each.
        for x in Model.all where x.id != "48k" {
            let y = Fleet.shared.new(model: x.id)
            y.toggleSpeed()
            check("\(x.id) starts", y.isOn, y.error ?? "")
            // (A QL's screen has no words on it once it's ready.)
            check("\(x.id) shows something", await until(1.5) { Set(y.host?.published.picture.pixels ?? []).count > 1 && (x.id == "ql" || !screen(y).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) }, "\(y.host?.published.picture.width ?? 0)x\(y.host?.published.picture.height ?? 0) \(screen(y).trimmingCharacters(in: .whitespacesAndNewlines).prefix(40))")
            y.toggleSpeed()
            await wait(0.2)
            shoot(.console, "model-\(x.id)")
            y.error = nil
            Fleet.shared.close(y)
        }

        // The network.
        let n = NetworkSession.shared
        Windows.open(.network); await wait(0.5); shoot(.network, "network-start")
        n.begin(NetworkTemplate.all[0])
        check("a network's two machines", n.stations.count == 2, n.error ?? "")
        if n.stations.count == 2 {
            check("a message gets across", await until(8) { screen(n.stations[1]).contains("Message 1 from") }, screen(n.stations[1]).trimmingCharacters(in: .whitespacesAndNewlines))
            await wait(0.5); shoot(.network)
            let u = folder.appendingPathComponent("net.\(NetworkSession.fileType)")
            do { try n.write(u); n.open(u) } catch { check("saves a network", false, error.localizedDescription) }
            check("opens a network", n.stations.count == 2 && n.error == nil, n.error ?? "")
            await wait(0.4)
            check("as it was", screen(n.stations.last).contains("Message"))
        }
        n.end()
        Windows.close(.network)

        Fleet.shared.bring(m)
        for w in [Windows.ID.library, .hardware, .keyboard, .guide, .agentSetup, .agentLog, .whatsNew] {
            Windows.open(w)
            await wait(0.5)
            shoot(w)
            Windows.close(w)
        }
        check("the guides are there", Guide.pages.count >= 8, "\(Guide.pages.count)")
        await shoot(GameLibraryView(shelf: .classics), "library-classics", 980, 700)
        await shoot(GameLibraryView(shelf: .included), "library-included", 980, 700)
        if let g = GameLibrary.shared.games.first { await shoot(GameSheet(game: g), "game", 680, 600) }
        await shoot(GeneralSettings(), "settings-general", 600, 680)
        await shoot(PictureSettings(), "settings-picture", 600, 480)
        await shoot(KeyboardSettings(), "settings-keyboard", 600, 760)
        await shoot(ControllerSettings(), "settings-controllers", 600, 560)
        for k in ["zx80", "zx81", "ql"] { await shoot(KeyboardView(model: .named(k)!).padding(16).background(.black).environment(\.colorScheme, .dark), "keyboard-\(k)", 930, 330) }

        m.open(tape)
        _ = await until(10) { screen().contains("done") }
        check("no error at the end", m.error == nil, m.error ?? "")
        m.switchOff()
        check("switches off", !m.isOn)
        check("resumes where it was", Machine.hasResume(tape))
    }
}
