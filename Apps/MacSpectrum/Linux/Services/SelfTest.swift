import SinclairKit
import CGtk
import Foundation

/// With MACSPECTRUM_SELFTEST set to a folder, the app goes through its own
/// windows, saves a picture of each there, writes results.txt, and quits.
/// Its settings and files are its own.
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

    /// The console is whichever machine's in front.
    private static func shoot(_ id: Windows.ID, _ name: String? = nil) async {
        guard let w = id == .console ? Windows.existing(Fleet.shared.front) : Windows.existing(id) else { return check("window \(id.rawValue)", false) }
        await shoot(w as Widget, as: name ?? id.rawValue)
    }
    /// A window that isn't one of the app's own just now.
    private static func shoot(_ w: Window, _ name: String) async {
        w.present()
        await wait(0.6)
        await shoot(w as Widget, as: name)
        w.close()
    }
    private static func shoot(_ w: Widget, as name: String) async {
        let u = folder.appendingPathComponent("\(name).png")
        await Capture.writeAfterPaint(w, to: u.path)
        let size = (try? FileManager.default.attributesOfItem(atPath: u.path)[.size] as? Int) ?? 0
        check("window \(name)", size > 2000, "\(w.width)x\(w.height), \(size) bytes")
    }
    /// A menu's command, as its key would have it.
    private static func choose(_ command: String, _ key: String) {
        let c = Commands.all.first { $0.id == command }
        check("\(key) is \(command)’s", c?.keys.contains(key) == true)
        g_action_group_activate_action(OpaquePointer(Application.shared.app), command, nil)
    }

    static func start() {
        // (Its windows may well be behind somebody's.)
        let activity = ProcessInfo.processInfo.beginActivity(options: .userInitiated, reason: "Testing")
        Task {
            await run()
            Updates.test { check($0, $1) }
            ProcessInfo.processInfo.endActivity(activity)
            check("finished", true)
            Application.shared.quit()
        }
    }

    private static func run() async {
        await wait(1.5)
        check("opens", Windows.existing(.welcome)?.isVisible == true)
        await shoot(.welcome)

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
        await shoot(.console)
        AppSettings.shared.monitor = .green; await wait(0.3); await shoot(.console, "green")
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
        Windows.open(.tape); await wait(0.8); await shoot(.tape)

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
        choose("step-into", "F7")
        check("F7 steps into", await until(2) { m.paused && d.pc == next }, "\(hex4(d.pc)) and \(hex4(next))")
        await wait(0.3)
        choose("step-back", "<Shift>F7")
        check("and ⇧F7 back", await until(2) { m.paused && d.pc == pc }, "\(hex4(d.pc)) and \(hex4(pc))")
        await wait(0.3)
        let then = m.host?.published.now ?? 0
        choose("step-frame", "F9")
        check("F9 runs to the next frame", await until(2) { m.paused && m.host?.published.now ?? 0 > then })
        await wait(0.4)
        await shoot(.debugger)
        d.run("delete_breakpoint", ["all": true])
        d.showsBasic = true
        d.step("basic")
        check("steps BASIC", await until(3) { m.paused && d.basicLine > 0 }, "\(d.basicLine) \(d.error ?? "")")
        await wait(0.6)
        check("has the variables", d.variables.contains { $0.name.hasPrefix("n") }, "\(d.variables.map(\.name))")
        await shoot(.debugger, "debugger-basic")
        // (It showed memory that wasn't there any more, and crashed.)
        if let w = Windows.existing(.debugger) {
            let was = (w.width, w.height)
            for h in [1000, 620, 900, 600] as [Int32] { w.setDefaultSize(width: Int32(was.0), height: h); await wait(0.3) }
            w.setDefaultSize(width: Int32(was.0), height: Int32(was.1))
            await wait(0.3)
            check("the debugger can be resized", d.memory.count == d.memoryRows * 16, "\(d.memory.count) bytes, \(d.memoryRows) rows")
        }
        check("no debugger errors", d.error == nil, d.error ?? "")
        d.showsBasic = false
        Windows.open(.graphics); await wait(0.8); await shoot(.graphics)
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
        check("prints", await until(15) { // (At its own speed, which is 21 rows a second.)
            PrintCentre.shared.dots.count >= 32 * 200 }, "\(PrintCentre.shared.dots.count / 32) rows")
        Windows.open(.printer); await wait(0.6); await shoot(.printer)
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
            Windows.open(.drives); await wait(0.9); await shoot(.drives, "drives-\(ext)"); Windows.close(.drives)
            // An agent that puts a blank in mustn't have what it writes next go over somebody's file.
            do {
                let was = try Data(contentsOf: u), note = folder.appendingPathComponent("Note.bin")
                try Data("Dear diary".utf8).write(to: note)
                for a: JSON in [["do": "blank", "drive": 0], ["do": "add", "drive": 0, "path": note.path, "name": "note"]] { if let r = try x.host?.command("disc", a) { x.forget(r.gone) } }
                await wait(2.5)
                check("\(ext): it's safe after an agent's blank", try Data(contentsOf: u) == was && x.drives[0] == nil)
            } catch { check("\(ext): an agent's blank", false, "\(error)") }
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
            await shoot(.console, "model-\(x.id)")
            y.error = nil
            Fleet.shared.close(y)
        }

        // The network.
        let n = NetworkSession.shared
        Windows.open(.network); await wait(0.5); await shoot(.network, "network-start")
        n.begin(NetworkTemplate.all[0])
        check("a network's two machines", n.stations.count == 2, n.error ?? "")
        if n.stations.count == 2 {
            check("a message gets across", await until(8) { screen(n.stations[1]).contains("Message 1 from") }, screen(n.stations[1]).trimmingCharacters(in: .whitespacesAndNewlines))
            await wait(0.5); await shoot(.network)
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
            await shoot(w)
            Windows.close(w)
        }
        check("the guides are there", Guide.pages.count >= 8, "\(Guide.pages.count)")
        for (shelf, name) in [(LibraryWindow.Shelf.classics, "library-classics"), (.included, "library-included")] { await shoot(LibraryWindow.make(shelf), name) }
        if let g = GameLibrary.shared.games.first {
            let s = GameSheet.show(g, over: Windows.existing(m))
            await wait(0.6)
            await shoot(s as Widget, as: "game")
            s.close()
        }
        SettingsWindow.show()
        await wait(0.6)
        if let d = SettingsWindow.open {
            for p in ["general", "picture", "keyboard", "controllers"] { SettingsWindow.pages?.visible = p; await wait(0.5); await shoot(d as Widget, as: "settings-\(p)") }
            d.close()
        } else { check("window settings", false) }
        for k in ["zx80", "zx81", "ql"] {
            let b = Keyboard()
            b.model = .named(k)!
            let w = toolWindow("Keyboard", -1, -1, b.box)
            w.style("key-window")
            await shoot(w, "keyboard-\(k)")
        }

        m.open(tape)
        _ = await until(10) { screen().contains("done") }
        check("no error at the end", m.error == nil, m.error ?? "")
        m.switchOff()
        check("switches off", !m.isOn)
        check("resumes where it was", Machine.hasResume(tape))
    }
}
