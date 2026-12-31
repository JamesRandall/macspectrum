import SinclairKit
import CGtk
import Foundation

/// The tape deck: a counter, what's on the tape, and recording.
@MainActor
enum TapeWindow {
    private struct File: Equatable { var name: String, kind: String, first: Int, length: Int, seconds: Double }
    private struct Block: Equatable { var name: String, seconds: Double, bytes: Int }

    static func make() -> Window {
        let title = WindowTitle("Tape Deck")
        let w = toolWindow("Tape Deck", 480, 700, header: HeaderBar(title: title), aboutFront { deck($0, title) })
        w.minimumSize(width: 440, height: 560)
        return w
    }

    private static func time(_ s: Double) -> String { String(format: "%d:%02d", Int(s) / 60, Int(s) % 60) }

    private static func deck(_ m: Machine, _ title: WindowTitle) -> Widget {
        var deck: JSON = [:], files: [File] = [], blocks: [Block] = []
        func flag(_ k: String) -> Bool { deck[k] as? Bool ?? false }
        func number(_ k: String) -> Double { (deck[k] as? NSNumber)?.doubleValue ?? 0 }
        let cassette = Cassette()
        let at = Label("", style: "numeric", "dim-label"), length = Label("", style: "numeric", "dim-label")
        // (While it's being dragged, it's the user's.)
        var setting = false
        let slider = Scale(value: 0, range: 0...1, step: 1) { v in if !setting { deck["seconds"] = v; m.deck("seek", ["seconds": v]) } }.drawValue(false).expand(horizontal: true).accessibleLabel("Position")
        let counter = Box(.horizontal, spacing: 10) { at; slider; length }, recorded = Label("", style: "numeric", "dim-label")

        func key(_ name: String, _ icon: String, _ help: String, _ run: @escaping () -> Void) -> Button {
            Button(child: Box(.vertical, spacing: 3) { Icon(icon); Label(name, style: "deck-name").xalign(0.5) }, run).style("deck-key", "flat").tooltip(help).accessibleLabel(name.capitalized).expand(horizontal: true)
        }
        let rec = key("REC", "media-record-symbolic", "A blank tape, ready to SAVE to") { m.deck("record") }.style("rec")
        let play = key("PLAY", "media-playback-start-symbolic", "Play") { m.deck("play") }
        let rew = key("REW", "media-seek-backward-symbolic", "Back to the start") { m.deck("rewind") }
        let stop = key("STOP", "media-playback-stop-symbolic", "Stop") { if flag("recording") { m.saveRecording() } else { m.deck("stop") } }
        let eject = key("EJECT", "media-eject-symbolic", "Put a tape in") { if flag("tape") { m.deck("eject") } else { m.insertTape() } }
        let top = Box(.vertical, spacing: 14) {
            cassette.area
            counter
            recorded
            Box(.horizontal, spacing: 8) { rec; play; rew; stop; eject }.homogeneous()
        }.margin(18), panel = Box(.vertical) { top }.style("dark-panel")

        // What's on it.
        func wind(_ s: Double) { m.deck("seek", ["seconds": s]) }
        let filesTable = Table(), blocksTable = Table()
        filesTable.column("Name", expand: true) { files[$0].name.isEmpty ? "(no name)" : files[$0].name }
        filesTable.column("Kind", width: 100) { files[$0].kind }
        filesTable.column("Starts at", width: 84) { first(files[$0]) }
        filesTable.column("Length", width: 66, alignRight: true) { "\(files[$0].length)" }
        filesTable.column("At", width: 54, alignRight: true) { time(files[$0].seconds) }
        filesTable.onActivate { wind(files[$0].seconds) }.tooltip("Double-click one to wind the tape to it")
        blocksTable.column("Block", expand: true) { blocks[$0].name }
        blocksTable.column("Bytes", width: 70, alignRight: true) { blocks[$0].bytes > 0 ? "\(blocks[$0].bytes)" : "" }
        blocksTable.column("At", width: 54, alignRight: true) { time(blocks[$0].seconds) }
        blocksTable.onActivate { wind(blocks[$0].seconds) }.tooltip("Double-click one to wind the tape to it")
        let empty = StatusPage(title: "").compact()
        let tabs = Tabs([("Files", Overlay(ScrolledWindow(filesTable).expand()) { empty }), ("Blocks", ScrolledWindow(blocksTable).expand())])
        tabs.group.align(horizontal: GTK_ALIGN_CENTER).margin(8)

        let fast = CheckButton("Load at full speed", isOn: AppSettings.shared.fastTape) { on in if AppSettings.shared.fastTape != on { AppSettings.shared.fastTape = on; m.optionsChanged() } }.tooltip("Tapes load in seconds, not minutes")
        let hear = CheckButton("Hear it", isOn: AppSettings.shared.tapeSound) { on in if AppSettings.shared.tapeSound != on { AppSettings.shared.tapeSound = on; m.optionsChanged() } }
        fast.track { fast.isOn = AppSettings.shared.fastTape; hear.isOn = AppSettings.shared.tapeSound }
        let whole = Box(.vertical) { panel; tabs.group; tabs.stack; Separator(); Box(.horizontal) { fast.expand(horizontal: true); hear }.margin(10) }
        let ql = StatusPage(icon: "media-tape-symbolic", title: "The QL has Microdrives", description: "It never had a tape deck. See Machine ▸ Drives.")
        let pages = Stack().add(whole, name: "deck").add(ql, name: "ql").expand()

        func show() {
            let isIn = flag("tape"), recording = flag("recording"), playing = flag("playing"), l = number("length")
            cassette.show(title: m.tape?.title ?? (recording ? "Recording" : isIn ? "A tape" : ""), wound: l > 0 ? number("seconds") / l : 0, turning: (playing || recording) && !m.paused, isIn: isIn || recording)
            counter.isVisible = l > 0
            recorded.isVisible = l <= 0 && recording
            recorded.text = "Recorded \(time(number("recorded")))"
            if l > 0 {
                at.text = time(number("seconds")); length.text = time(l)
                setting = true
                gtk_range_set_range(cast(slider.widget), 0, max(1, l))
                slider.value = min(number("seconds"), l)
                setting = false
            }
            rec.setStyle("on", recording); play.setStyle("on", playing && !recording)
            play.isEnabled = isIn; rew.isEnabled = isIn
            stop.tooltip(recording ? "Stop, and keep the tape in a file" : "Stop")
            eject.tooltip(isIn ? "Take the tape out" : "Put a tape in")
            empty.isVisible = files.isEmpty
            empty.title = isIn ? "No ordinary files" : "No tape"
            empty.detail = isIn ? "This tape’s blocks are in a form of its own, as games with their own loaders have." : "Put in a TAP, TZX, P, O, CSW or WAV file, or press REC for a blank one."
            title.subtitle = m.isOn ? m.tape?.title == m.title ? m.title : "\(m.title): \(m.tape?.title ?? (isIn ? "a tape" : "empty"))" : "Nothing’s switched on"
        }
        poll(whole, { 200 }, { { s in Handed((s.object("status")["tape"] as? JSON) ?? [:]) } }) { deck = $0.value; show() }
        func contents() {
            Task { @MainActor in
                let c = (try? await m.host?.answer { s in Handed(s.object("tape")["contents"] as? JSON ?? [:]) })?.value ?? [:]
                let f = (c["files"] as? [JSON] ?? []).map {
                    File(name: $0["name"] as? String ?? "", kind: $0["kind"] as? String ?? "", first: $0["first"] as? Int ?? 0, length: $0["length"] as? Int ?? 0, seconds: ($0["seconds"] as? NSNumber)?.doubleValue ?? 0)
                }
                let b = (c["blocks"] as? [JSON] ?? []).map { Block(name: $0["name"] as? String ?? "", seconds: ($0["seconds"] as? NSNumber)?.doubleValue ?? 0, bytes: $0["bytes"] as? Int ?? 0) }
                if f != files { files = f; filesTable.reload(count: f.count) }
                if b != blocks { blocks = b; blocksTable.reload(count: b.count) }
                show()
            }
        }
        whole.track { _ = (m.mediaNumber, m.isOn); MainLoop.after(0) { contents() } }
        pages.track { pages.visible = m.model.family == .ql ? "ql" : "deck"; whole.isEnabled = m.isOn }
        pages.onDropFiles { u, _, _ in
            guard let u = u.first(where: { (Machine.tapeTypes + ["zip"]).contains($0.pathExtension.lowercased()) }) else { return false }
            m.insert(u)
            return true
        }
        show()
        return pages
    }

    /// A program's line, or code's address.
    private static func first(_ f: File) -> String { f.first >= 32768 && !f.kind.lowercased().contains("code") ? "" : f.kind.lowercased().contains("code") ? "$" + hex4(UInt32(f.first)) : "line \(f.first)" }
}

/// A cassette, turning.
@MainActor
final class Cassette {
    let area: DrawingArea
    private var title = "", wound = 0.0, turning = false, isIn = false

    init() {
        weak var me: Cassette?
        area = moving(380, 170, 30, while: { me?.turning ?? false }) { c, w, h, t in me?.draw(c, w, h, t) }
        me = self
        area.keep(self)
        area.align(horizontal: GTK_ALIGN_CENTER)
    }
    func show(title t: String, wound w: Double, turning on: Bool, isIn i: Bool) {
        guard (t, w, on, i) != (title, wound, turning, isIn) else { return }
        (title, wound, turning, isIn) = (t, w, on, i)
        area.accessibleLabel(i ? "A cassette: \(t)" : "No cassette")
        area.queueDraw()
    }
    private func draw(_ c: Cairo, _ w: Double, _ h: Double, _ time: Double) {
        let grey = { (v: Double) in Paint(v, v, v) }, label = Paint(0.97, 0.95, 0.88)
        c.roundedRectangle(0, 0, w, h, radius: 10); c.paint(grey(0.07)); c.fill()
        guard isIn else {
            let s = c.measure("Empty", font: "Sans 15px")
            c.color(1, 1, 1, 0.35)
            c.text("Empty", x: (w - s.width) / 2, y: (h - s.height) / 2, font: "Sans 15px")
            return
        }
        c.roundedRectangle(8, 8, w - 16, h - 16, radius: 10)
        c.shade((0, 8), (0, h - 8), [(grey(0.3), 1), (grey(0.2), 1)])
        let x = 26.0, y = 20.0, lw = w - 52, lh = h - 40
        c.save()
        c.roundedRectangle(x, y, lw, lh, radius: 6); c.clip()
        c.paint(label); c.rectangle(x, y, lw, lh); c.fill()
        c.color(0, 0, 0)
        let s = c.measure(title, font: "Sans Bold 15px")
        c.text(title, x: x + 12, y: y + (32 - s.height) / 2, font: "Sans Bold 15px", width: lw - 24)
        for (i, p) in Look.stripes.enumerated() { c.paint(p, 0.85); c.rectangle(x + Double(i) * lw / 4, y + 32, lw / 4 + 0.5, 5); c.fill() }
        let top = y + 37, tall = lh - 37
        c.roundedRectangle(x + 56, top + 8, lw - 112, tall - 16, radius: 6); c.paint(grey(0.1)); c.fill()
        let turn = turning ? time : 0
        reel(c, w / 2 - 72, top + tall / 2, turn, 1 - wound)
        reel(c, w / 2 + 72, top + tall / 2, turn, wound)
        c.restore()
    }
    private func reel(_ c: Cairo, _ x: Double, _ y: Double, _ t: Double, _ full: Double) {
        c.paint(Paint(0.32, 0.2, 0.14)); c.circle(x, y, radius: 17 + 15 * full); c.fill()
        c.color(0.92, 0.92, 0.92); c.circle(x, y, radius: 15); c.fill()
        c.color(0.2, 0.2, 0.2)
        for i in 0..<6 {
            c.save()
            c.translate(x, y)
            cairo_rotate(c.context, (Double(i) * 60 + (t * 140).truncatingRemainder(dividingBy: 360)) * .pi / 180)
            c.rectangle(-1.5, -13.5, 3, 7); c.fill()
            c.restore()
        }
    }
}
