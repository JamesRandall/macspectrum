import SinclairKit
import CGtk
import Foundation

/// Memory as pictures: find the sprites, fonts and screens in a game.
@MainActor
final class GraphicsWindow {
    enum Layout: String, CaseIterable { case rows = "Line by line", cells = "In characters", screen = "The Spectrum’s screen" }
    enum Colours: String, CaseIterable { case two = "Two colours", four = "QL, four", eight = "QL, eight" }
    private let m: Machine
    private var address: UInt32 = 0x4000, colours = Colours.two, across = 32, down = 192, layout = Layout.screen, masked = false
    private var image: CGImage?
    private var over: String? { didSet { if over != oldValue { under.text = over ?? "—" } } }
    private var settling = false

    private let picture = DotView(), under = Label("—", style: "numeric")
    private lazy var field = EntryRow("Address", text: "$4000")
    private lazy var colourRow = ComboRow("Colours", items: Colours.allCases.map(\.rawValue)) { [unowned self] in if !settling { colours = Colours.allCases[$0] } }
    private lazy var layoutRow = ComboRow("Laid out", items: Layout.allCases.map(\.rawValue), selected: 2) { [unowned self] in if !settling { layout = Layout.allCases[$0]; maskRow.isEnabled = layout == .rows } }
    private lazy var acrossRow = SpinRow("Bytes across", value: 32, range: 1...128) { [unowned self] in if !settling { across = Int($0) } }
    private lazy var downRow = SpinRow("Lines", value: 192, range: 8...512, step: 8) { [unowned self] in if !settling { down = Int($0) } }
    private lazy var maskRow = SwitchRow("Every other byte’s a mask") { [unowned self] in masked = $0 }

    /// How wide the picture is: a QL's eight colours have fat pixels.
    private var width: Int { across * (colours == .two ? 8 : 4) }
    /// How it's copied, for whichever machine's in front.
    private static var copies: (() -> Void)?

    static func make() -> Window {
        let title = WindowTitle("Graphics"), copy = Button(icon: "edit-copy-symbolic") { copies?() }.tooltip("Copy the picture")
        let w = toolWindow("Graphics", 960, 620, header: HeaderBar(title: title).end(copy), aboutFront { GraphicsWindow($0).page() })
        w.minimumSize(width: 740, height: 460)
        w.track { let m = Fleet.shared.front; title.subtitle = m.isOn ? m.title : "Nothing’s switched on"; copy.isEnabled = m.isOn }
        w.onDestroy { copies = nil }
        return w
    }
    private init(_ m: Machine) { self.m = m }

    private func page() -> Widget {
        picture.zoom = 3
        picture.area.accessibleLabel("Memory as a picture").align(horizontal: GTK_ALIGN_START, vertical: GTK_ALIGN_START).margin(16)
        // (Where a dot is, as a byte.)
        let byte = { [unowned self] (x: Double, y: Double) in picture.dot(x, y).map { "$" + hex4(place($0.x * across / width, $0.y)) } }
        let motion = MotionController()
        motion.onMotion { [unowned self] x, y in over = byte(x, y) }
        motion.onLeave { [unowned self] in over = nil }
        picture.area.add(motion)
        picture.area.onClick { _, x, y in if let a = byte(x, y) { Clipboard.setText(a) } }

        adw_entry_row_set_show_apply_button(cast(field.widget), 1)
        field.object.on("apply") { [unowned self] in go() }
        field.object.on("entry-activated") { [unowned self] in go() }
        maskRow.isEnabled = false
        let font = Button("The Font") { [unowned self] in font() }
        font.isEnabled = m.model.family != .ql
        let zoom = Scale(value: 3, range: 1...10, step: 0.25) { [unowned self] in picture.zoom = $0 }.drawValue(false).size(width: 150).accessibleLabel("Zoom")
        let settings = PreferencesPage {
            PreferencesGroup {
                field
                ActionRow("Go to").suffix(Box(.horizontal, spacing: 6) { Button("The Screen") { [unowned self] in screen() }; font }.align(vertical: GTK_ALIGN_CENTER))
                by("By a page", "page", "go-previous-symbolic", "go-next-symbolic") { [unowned self] in across * down }
                by("By a line", "line", "go-previous-symbolic", "go-next-symbolic") { [unowned self] in across }
                by("By a byte", "byte", "list-remove-symbolic", "list-add-symbolic") { 1 }
            }
            PreferencesGroup { colourRow; layoutRow; acrossRow; downRow; maskRow }
            PreferencesGroup { ActionRow("Zoom").suffix(zoom); ActionRow("Under the pointer").suffix(under) }
        }.size(width: 350)
        for r in [colourRow, layoutRow] { linux_preferences_combo_row_full_labels(cast(r.widget)) }
        let split = Paned(.horizontal, start: ScrolledWindow(picture.area).expand().style("dark-view"), end: settings, position: 610).resizes(start: true, end: false).expand()
        split.keep(self)
        split.track { [unowned self] in split.isEnabled = m.isOn }
        poll(split, { 100 }, { [unowned self] in asked() }) { [unowned self] i in if let i { image = i; picture.show(i) } }
        Self.copies = { [weak self] in if let i = self?.image { Platform.copy(i) } }
        screen()
        return split
    }

    private func by(_ title: String, _ one: String, _ minus: String, _ plus: String, _ n: @escaping @MainActor () -> Int) -> Widget {
        ActionRow(title).suffix(Box(.horizontal, spacing: 6) {
            Button(icon: minus) { [unowned self] in move(-n()) }.tooltip("Back a \(one)")
            Button(icon: plus) { [unowned self] in move(n()) }.tooltip("On a \(one)")
        }.align(vertical: GTK_ALIGN_CENTER))
    }
    private func move(_ n: Int) { address = UInt32(clamping: max(0, Int(address) + n)); field.text = "$" + hex4(address) }
    private func go() {
        let e = field.text
        Task { @MainActor in if let a = try? await m.host?.answer({ $0.object("evaluate", ["expression": e])["value"].map(u32) }) { address = a; field.text = "$" + hex4(a) } }
    }
    private func settle(_ at: UInt32, _ a: Int, _ d: Int, _ l: Layout, _ c: Colours) {
        settling = true
        (address, across, down, layout, colours) = (at, a, d, l, c)
        field.text = "$" + hex4(at)
        (colourRow.selected, layoutRow.selected, acrossRow.value, downRow.value) = (Colours.allCases.firstIndex(of: c)!, Layout.allCases.firstIndex(of: l)!, Double(a), Double(d))
        maskRow.isEnabled = l == .rows
        settling = false
    }
    private func screen() {
        switch m.model.family {
        case .spectrum: settle(0x4000, 32, 192, .screen, .two)
        case .ql: settle(0x20000, 128, 256, .rows, .four)
        case .zx81: font()
        }
    }
    private func font() {
        // (Upright, each character's eight bytes together.)
        let spectrum = m.model.family == .spectrum
        settle(spectrum ? 0x3D00 : m.model.id == "zx80" ? 0x0E00 : 0x1E00, 16, spectrum ? 48 : 32, .cells, .two)
    }

    /// The address of a byte of the picture.
    private func place(_ x: Int, _ y: Int) -> UInt32 { Self.place(x, y, address, across, layout, masked) }
    private nonisolated static func place(_ x: Int, _ y: Int, _ address: UInt32, _ across: Int, _ layout: Layout, _ masked: Bool) -> UInt32 {
        switch layout {
        case .rows: address &+ UInt32((y * across + x) * (masked ? 2 : 1) + (masked ? 1 : 0))
        case .cells: address &+ UInt32((y / 8 * across + x) * 8 + y % 8)
        // Thirds of the screen, then lines of each row of characters.
        case .screen: address &+ UInt32((y / 64) << 11 | (y & 7) << 8 | (y >> 3 & 7) << 5) &+ UInt32(x)
        }
    }

    /// What it shows now, for the emulation thread to draw.
    private func asked() -> @Sendable (Sinclair) throws -> CGImage? {
        let (at, a, d, l, m, k, w) = (address, across, down, layout, masked, colours, width)
        return { s in
            let places = (0..<d).flatMap { y in (0..<a).map { Self.place($0, y, at, a, l, m) } }
            guard let low = places.min(), let high = places.max(), high - low < 1 << 20 else { return nil }
            let b = s.peek(low, Int(high - low) + 1), attributes = l == .screen ? s.peek(at &+ 6144, 768) : []
            var px = [UInt32](repeating: 0, count: w * d)
            for (n, at) in places.enumerated() {
                let v = Int(b[Int(at - low)]), x = n % a, y = n / a
                switch k {
                case .two:
                    var ink: UInt32 = 0xFFFF_FFFF, paper: UInt32 = 0xFF00_0000
                    if l == .screen, x < 32, y < 192 {
                        let c = attributes[y / 8 * 32 + x], bright: UInt32 = c & 64 != 0 ? 255 : 205
                        let rgb = { (i: UInt8) in 0xFF00_0000 | (i & 1 != 0 ? bright << 16 : 0) | (i & 4 != 0 ? bright << 8 : 0) | (i & 2 != 0 ? bright : 0) }
                        (ink, paper) = (rgb(c & 7), rgb(c >> 3 & 7))
                    }
                    for i in 0..<8 { px[y * w + x * 8 + i] = v >> (7 - i) & 1 != 0 ? ink : paper }
                case .four, .eight:
                    // Words: the green bits (and flash), then the red (and blue).
                    guard x % 2 == 0, x + 1 < a, n + 1 < places.count else { continue }
                    let g = v, r = Int(b[Int(places[n + 1] - low)])
                    let rgb = { (red: Bool, green: Bool, blue: Bool) -> UInt32 in 0xFF00_0000 | (blue ? 0xFF_0000 : 0) | (green ? 0xFF00 : 0) | (red ? 0xFF : 0) }
                    for i in 0..<8 {
                        if k == .four {
                            let (gg, rr) = (g >> (7 - i) & 1 != 0, r >> (7 - i) & 1 != 0)
                            px[y * w + x * 4 + i] = rgb(rr, gg, rr && gg)
                        } else {
                            let j = 6 - i / 2 * 2
                            px[y * w + x * 4 + i] = rgb(r >> (j + 1) & 1 != 0, g >> (j + 1) & 1 != 0, r >> j & 1 != 0)
                        }
                    }
                }
            }
            return CGImage.pixels(px, width: w, height: d)
        }
    }
}
