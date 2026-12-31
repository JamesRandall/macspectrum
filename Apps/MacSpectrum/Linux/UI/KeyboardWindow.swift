import SinclairKit
import CGtk
import Foundation

/// A picture of the keyboard, to press with the mouse and to see what each key types.
@MainActor
enum KeyboardWindow {
    static func make() -> Window {
        let title = WindowTitle("Keyboard"), k = Keyboard()
        let w = toolWindow("Keyboard", -1, -1, header: HeaderBar(title: title), k.box)
        w.style("key-window").resizable(false)
        w.track {
            let m = Fleet.shared.front
            title.subtitle = m.isOn ? m.title : "Nothing’s switched on"
            k.model = m.model
        }
        w.onDestroy { InputCenter.shared.hold([]) }
        return w
    }
}

@MainActor
final class Keyboard {
    let box = Box(.vertical, spacing: 10).margin(16)
    private let grid = DrawingArea { _, _, _ in }
    private let hint = Label("", style: "dim-label").xalign(0).wrap()
    /// Shifts stay down for the next key.
    private var shifts: Set<String> = []
    private var down: KeyCap?, pressedAt = Date.distantPast
    private var caps: [(key: KeyCap, x: Double, y: Double, w: Double)] = []
    var model = Model.standard { didSet { if model != oldValue { lay() } } }
    private var size: Double { model.family == .ql ? 46 : 74 }
    private var tall: Double { model.family == .ql ? 42 : model.family == .spectrum ? 68 : 56 }

    init() {
        grid.setDraw { [weak self] c, _, _ in self?.draw(c) }
        let click = ClickGesture()
        click.onPressed { [weak self] _, x, y in
            guard let self, let k = caps.first(where: { x >= $0.x && x < $0.x + $0.w && y >= $0.y && y < $0.y + self.tall }) else { return }
            press(k.key)
        }
        click.onReleased { [weak self] _, _, _ in self?.release() }
        // (The button can come up somewhere else.)
        click.object.on("unpaired-release") { [weak self] in self?.release() }
        grid.object.on("unmap") { [weak self] in self?.release() }
        grid.add(click)
        grid.keep(self)
        grid.align(horizontal: GTK_ALIGN_START)
        box.append(grid)
        box.append(hint)
        lay()
    }

    private func lay() {
        shifts = []
        caps = []
        var most = 0.0
        let rows = KeyboardPicture.rows(model)
        for (i, r) in rows.enumerated() {
            var x = model.family == .ql ? 0 : [0, 0.5, 0.75, 0][i] * size
            for k in r {
                let w = size * k.width + 5 * (k.width - 1)
                caps.append((k, x, Double(i) * (tall + 5), w))
                x += w + 5
            }
            most = max(most, x - 5)
        }
        grid.contentSize(width: Int32(most.rounded(.up)), height: Int32(Double(rows.count) * (tall + 5) - 5))
        grid.accessibleLabel("The \(model.name)’s keyboard")
        hint.text = switch model.id {
        case "zx80", "zx81", "ts1000": "Click a key to press it. SHIFT stays down for the next one. At the start of a line, a letter types its whole keyword: \(model.id == "zx80" ? "O" : "P") is PRINT."
        case "ql": "Click a key to press it. SHIFT, CTRL and ALT stay down for the next one."
        case "16k", "48k", "plus": "Click a key to press it. At the K cursor, a letter types its white keyword. The shifts stay down for the next key; both together (E mode) give the words above, and with SYMBOL SHIFT those below."
        default: "Click a key to press it. In 128 BASIC, words are typed in full; the keywords are for 48 BASIC."
        }
        hint.maxWidthChars(Int32(most / 8))
        grid.queueDraw()
    }

    private func isShift(_ k: KeyCap) -> Bool { ["caps shift", "symbol shift", "shift", "control", "alt"].contains(k.key) }
    private func press(_ k: KeyCap) {
        guard down?.id != k.id else { return }
        down = k
        pressedAt = .now
        grid.queueDraw()
        if isShift(k) {
            if shifts.remove(k.key) == nil { shifts.insert(k.key) }
            // (Both of the Spectrum's at once are a key of their own: extended mode.)
            if shifts.isSuperset(of: ["caps shift", "symbol shift"]) { hold(Array(shifts)) }
        } else { hold(Array(shifts) + [k.key]) }
    }
    private func release() {
        guard let k = down else { return }
        // Long enough to be noticed.
        let left = 0.09 - Date.now.timeIntervalSince(pressedAt), both = shifts.count == 2 && shifts.contains("symbol shift")
        down = nil
        Task { @MainActor in
            if left > 0 { try? await Task.sleep(for: .seconds(left)) }
            if !isShift(k) || both { shifts = []; InputCenter.shared.hold([]) }
            grid.queueDraw()
        }
    }
    private func hold(_ names: [String]) { InputCenter.shared.hold(names.flatMap { Keys.codes($0, model.family) ?? [] }) }

    // MARK: Drawing

    private static let red = Paint(1, 0.35, 0.3)
    /// The colours' names are in their colours.
    private static let colours = ["BLUE": Paint(0.35, 0.5, 1), "RED": Paint(1, 0.27, 0.23), "MAGENTA": Paint(1, 0.3, 1), "GREEN": Paint(0.19, 0.82, 0.35), "CYAN": Paint(0.39, 0.82, 1),
                                  "YELLOW": Paint(1, 0.84, 0.04), "WHITE": Paint(1, 1, 1), "BLACK": Paint(0.6, 0.6, 0.6)]

    /// Words in the middle of a space (or at its right), smaller if they have to be.
    private func words(_ c: Cairo, _ s: String, _ px: Double, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ p: Paint, _ a: Double = 1, right: Bool = false, weight: String = "Bold") {
        guard !s.isEmpty else { return }
        var px = px
        while true {
            let font = "Sans \(weight) \(px)px", m = c.measure(s, font: font)
            if m.width <= w || px < 6 {
                c.paint(p, a)
                c.text(s, x: right ? x + w - m.width : x + (w - m.width) / 2, y: y + (h - m.height) / 2, font: font)
                return
            }
            px -= 0.5
        }
    }

    private func draw(_ c: Cairo) {
        let f = model.family, white = Paint(1, 1, 1), rubber = ["16k", "48k"].contains(model.id)
        for (k, x, y0, w) in caps {
            let pressed = down?.id == k.id, on = pressed || shifts.contains(k.key), letter = k.main.count <= 2 && f != .ql, y = y0 + (pressed ? 1 : 0)
            let over = f == .spectrum ? 11.0 : 0, under = f != .ql && model.id != "zx80" ? 11.0 : 0, top = y + over, h = tall - over - under
            if over > 0 { words(c, k.above, 8, x, y, w, 10, Self.colours[k.above] ?? Paint(0.19, 0.82, 0.35)) }
            if under > 0 { words(c, k.below, 8, x, y + tall - 10, w, 10, f == .spectrum ? Self.red : white, f == .spectrum ? 1 : 0.8) }
            c.roundedRectangle(x, top, w, h, radius: rubber ? 7 : 5)
            c.shade((0, top), (0, top + h), rubber ? [(Paint(0.5, 0.54, 0.58), 1), (Paint(0.4, 0.44, 0.48), 1)] : [(Paint(0.22, 0.22, 0.22), 1), (Paint(0.14, 0.14, 0.14), 1)])
            c.roundedRectangle(x + 0.5, top + 0.5, w - 1, h - 1, radius: rubber ? 7 : 5)
            if on { c.accent(); c.stroke(width: 2) } else { c.color(1, 1, 1, 0.14); c.stroke(width: 1) }
            if letter {
                let m = c.measure(k.main, font: "Sans Bold 17px")
                c.color(1, 1, 1)
                c.text(k.main, x: x + 7, y: top + (h - m.height) / 2, font: "Sans Bold 17px")
                let left = x + 9 + m.width, room = w - 16 - m.width
                words(c, k.red, k.red.count > 2 ? 8 : 12, left, top + h / 2 - 15, room, 14, Self.red, right: true)
                words(c, k.word, 8, left, top + h / 2 + 2, room, 12, white, right: true)
                continue
            }
            var lines: [(String, Double, Paint)] = []
            if f == .ql, !k.red.isEmpty { lines.append((k.red, 10, white)) }
            let shift = k.key == "symbol shift" || k.key == "shift" && f == .zx81
            let parts = k.main.contains(" ") ? k.main.split(separator: " ", maxSplits: 1).map(String.init) : [k.main]
            for p in parts { lines.append((p, f == .ql && k.main.count == 1 ? 13 : 9, shift ? Paint(1, 0.4, 0.35) : white)) }
            let r = k.red.trimmingCharacters(in: .whitespaces)
            if f == .zx81, !r.isEmpty { lines.append((r, 8, Self.red)) }
            var at = top + (h - lines.reduce(0) { $0 + $1.1 + 4 }) / 2
            for (s, px, p) in lines { words(c, s, px, x + 2, at, w - 4, px + 4, p); at += px + 4 }
        }
    }
}
