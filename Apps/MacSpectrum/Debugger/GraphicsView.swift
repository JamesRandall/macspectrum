import SinclairKit
import SwiftUI

/// Memory as pictures: find the sprites, fonts and screens in a game.
struct GraphicsView: View {
    @State private var fleet = Fleet.shared
    var body: some View { Finder(machine: fleet.front).id(fleet.front.id) }
}

private struct Finder: View {
    enum Layout: String, CaseIterable, Identifiable { case rows = "Line by line", cells = "In characters", screen = "The Spectrum’s screen"; var id: Self { self } }
    enum Colours: String, CaseIterable, Identifiable { case two = "Two colours", four = "QL, four", eight = "QL, eight"; var id: Self { self } }
    let machine: Machine
    @State private var address: UInt32 = 0x4000
    @State private var field = "$4000"
    @State private var colours = Colours.two
    @State private var across = 32
    @State private var down = 192
    @State private var layout = Layout.screen
    @State private var masked = false
    @State private var zoom = 3.0
    @State private var image: CGImage?
    @State private var over: String?

    private var isQL: Bool { machine.model.family == .ql }
    /// How wide the picture is: a QL's eight colours have fat pixels.
    private var width: Int { across * (colours == .two ? 8 : 4) }

    var body: some View {
        HSplitView {
            ScrollView([.horizontal, .vertical]) {
                if let image {
                    Image(decorative: image, scale: 1).resizable().interpolation(.none)
                        .frame(width: Double(width) * zoom, height: Double(down) * zoom)
                        .onContinuousHover { p in
                            if case .active(let at) = p {
                                let x = Int(at.x / zoom) * across / width, y = Int(at.y / zoom)
                                over = x >= 0 && y >= 0 && x < across && y < down ? "$\(hex4(Self.place(x, y, address, across, layout, masked)))" : nil
                            } else { over = nil }
                        }
                        .onTapGesture { if let over { NSPasteboard.general.clearContents(); NSPasteboard.general.setString(over, forType: .string) } }
                        .padding(16)
                        .accessibilityLabel("Memory from \(field) as a picture")
                }
            }
            .frame(minWidth: 420, maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(white: 0.12))
            Form {
                Section {
                    TextField("Address", text: $field).onSubmit { go(field) }
                    HStack {
                        Button("The Screen") { screen() }
                        Button("The Font") { font() }.disabled(isQL)
                    }
                    HStack { Text("By a page"); Spacer(); Button("◀︎") { move(-across * down) }.accessibilityLabel("Back a page"); Button("▶︎") { move(across * down) }.accessibilityLabel("On a page") }
                    HStack { Text("By a line"); Spacer(); Button("◀︎") { move(-across) }.accessibilityLabel("Back a line"); Button("▶︎") { move(across) }.accessibilityLabel("On a line") }
                    HStack { Text("By a byte"); Spacer(); Button("−") { move(-1) }.accessibilityLabel("Back a byte"); Button("+") { move(1) }.accessibilityLabel("On a byte") }
                }
                Section {
                    Picker("Colours", selection: $colours) { ForEach(Colours.allCases) { Text($0.rawValue).tag($0) } }
                    Picker("Laid out", selection: $layout) { ForEach(Layout.allCases) { Text($0.rawValue).tag($0) } }
                    Stepper("Bytes across: \(across)", value: $across, in: 1...128)
                    Stepper("Lines: \(down)", value: $down, in: 8...512, step: 8)
                    Toggle("Every other byte’s a mask", isOn: $masked).disabled(layout != .rows)
                }
                Section { Slider(value: $zoom, in: 1...10) { Text("Zoom") }; LabeledContent("Under the pointer", value: over ?? "—") }
            }
            .formStyle(.grouped).frame(minWidth: 270, idealWidth: 290, maxWidth: 330)
        }
        .frame(minWidth: 740, minHeight: 460)
        .navigationTitle("Graphics")
        .navigationSubtitle(machine.isOn ? machine.title : "Nothing’s switched on")
        .toolbar { Button { copy() } label: { Label("Copy", systemImage: "doc.on.doc") }.help("Copy the picture") }
        .disabled(!machine.isOn)
        .task { screen(); while !Task.isCancelled { await draw(); try? await Task.sleep(for: .milliseconds(100)) } }
    }

    private func move(_ n: Int) { address = UInt32(clamping: max(0, Int(address) + n)); field = "$" + hex4(address) }
    private func go(_ e: String) { machine.host?.send { s in
        guard let v = s.object("evaluate", ["expression": e])["value"] else { return }
        let a = u32(v)
        Task { @MainActor in address = a; field = "$" + hex4(a) }
    } }
    private func screen() {
        switch machine.model.family {
        case .spectrum: (address, across, down, layout, colours) = (0x4000, 32, 192, .screen, .two)
        case .ql: (address, across, down, layout, colours) = (0x20000, 128, 256, .rows, .four)
        case .zx81: font(); return
        }
        field = "$" + hex4(address)
    }
    private func font() {
        // (Upright, each character's eight bytes together.)
        let at: UInt32 = machine.model.family == .spectrum ? 0x3D00 : machine.model.id == "zx80" ? 0x0E00 : 0x1E00
        (address, across, down, layout, colours) = (at, 16, machine.model.family == .spectrum ? 48 : 32, .cells, .two)
        field = "$" + hex4(at)
    }

    /// The address of a byte of the picture.
    nonisolated private static func place(_ x: Int, _ y: Int, _ address: UInt32, _ across: Int, _ layout: Layout, _ masked: Bool) -> UInt32 {
        switch layout {
        case .rows: address &+ UInt32((y * across + x) * (masked ? 2 : 1) + (masked ? 1 : 0))
        case .cells: address &+ UInt32((y / 8 * across + x) * 8 + y % 8)
        // Thirds of the screen, then lines of each row of characters.
        case .screen: address &+ UInt32((y / 64) << 11 | (y & 7) << 8 | (y >> 3 & 7) << 5) &+ UInt32(x)
        }
    }

    private func draw() async {
        let (at, a, d, l, m, k, w) = (address, across, down, layout, masked, colours, width)
        let places = (0..<d).flatMap { y in (0..<a).map { Self.place($0, y, at, a, l, m) } }
        guard let low = places.min(), let high = places.max(), high - low < 1 << 20 else { return }
        let r = try? await machine.host?.answer { s -> CGImage? in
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
                    guard x % 2 == 0, n + 1 < places.count else { continue }
                    let g = v, r = Int(b[Int(places[n + 1] - low)])
                    let rgb = { (red: Bool, green: Bool, blue: Bool) in 0xFF00_0000 | (blue ? 0xFF_0000 : 0) | (green ? 0xFF00 : 0) | (red ? 0xFF : 0) as UInt32 }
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
        if let i = r ?? nil { image = i }
    }
    private func copy() {
        guard let image else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([NSImage(cgImage: image, size: .zero)])
    }
}
