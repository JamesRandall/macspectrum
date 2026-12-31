import SinclairKit
import SwiftUI

/// A picture of the keyboard, to press with the mouse and to see what each key types.
struct KeyboardWindow: View {
    @State private var fleet = Fleet.shared
    var body: some View {
        KeyboardView(model: fleet.front.model).padding(16)
            .background(Color(white: 0.09)).preferredColorScheme(.dark)
            .navigationTitle("Keyboard").navigationSubtitle(fleet.front.isOn ? fleet.front.title : "Nothing’s switched on")
            .onDisappear { InputCenter.shared.hold([]) }
    }
}

struct KeyboardView: View {
    let model: Model
    /// Shifts stay down for the next key.
    @State private var shifts: Set<String> = []
    @State private var down: String?
    @State private var pressedAt = Date.distantPast
    private var size: Double { model.family == .ql ? 46 : 74 }
    private var tall: Double { model.family == .ql ? 42 : model.family == .spectrum ? 68 : 56 }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 5) {
                ForEach(Array(KeyboardPicture.rows(model).enumerated()), id: \.offset) { i, r in
                    HStack(spacing: 5) { ForEach(r) { cap($0) } }.padding(.leading, model.family == .ql ? 0 : [0, 0.5, 0.75, 0][i] * size)
                }
            }
            Text(hint).font(.callout).foregroundStyle(.secondary).lineLimit(2, reservesSpace: true).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var hint: String {
        switch model.id {
        case "zx80", "zx81", "ts1000": "Click a key to press it. SHIFT stays down for the next one. At the start of a line, a letter types its whole keyword: \(model.id == "zx80" ? "O" : "P") is PRINT."
        case "ql": "Click a key to press it. SHIFT, CTRL and ALT stay down for the next one."
        case "16k", "48k", "plus": "Click a key to press it. At the K cursor, a letter types its white keyword. The shifts stay down for the next key; both together (E mode) give the words above, and with SYMBOL SHIFT those below."
        default: "Click a key to press it. In 128 BASIC, words are typed in full; the keywords are for 48 BASIC."
        }
    }
    private func isShift(_ k: KeyCap) -> Bool { ["caps shift", "symbol shift", "shift", "control", "alt"].contains(k.key) }

    private func press(_ k: KeyCap) {
        guard down != k.key else { return }
        down = k.key
        pressedAt = .now
        if isShift(k) {
            if shifts.remove(k.key) == nil { shifts.insert(k.key) }
            // (Both of the Spectrum's at once are a key of their own: extended mode.)
            if shifts.isSuperset(of: ["caps shift", "symbol shift"]) { hold(Array(shifts)); return }
        } else { hold(Array(shifts) + [k.key]) }
    }
    private func release(_ k: KeyCap) {
        // Long enough to be noticed.
        let left = 0.09 - Date.now.timeIntervalSince(pressedAt), both = shifts.count == 2 && shifts.contains("symbol shift")
        down = nil
        Task {
            if left > 0 { try? await Task.sleep(for: .seconds(left)) }
            if !isShift(k) || both { shifts = []; InputCenter.shared.hold([]) }
        }
    }
    private func hold(_ names: [String]) { InputCenter.shared.hold(names.flatMap { Keys.codes($0, model.family) ?? [] }) }

    private func cap(_ k: KeyCap) -> some View {
        let on = down == k.key || shifts.contains(k.key), rubber = ["16k", "48k"].contains(model.id), words = model.family != .ql && !["128k", "plus2", "plus2a", "plus3"].contains(model.id) || model.family == .spectrum
        let letter = k.main.count <= 2 && model.family != .ql
        return VStack(spacing: 1) {
            if model.family == .spectrum { Text(k.above).foregroundStyle(Self.colour(k.above) ?? .green).font(.system(size: 8, weight: .semibold)).frame(height: 10) }
            ZStack {
                RoundedRectangle(cornerRadius: rubber ? 7 : 5).fill(LinearGradient(colors: rubber ? [Color(red: 0.5, green: 0.54, blue: 0.58), Color(red: 0.4, green: 0.44, blue: 0.48)] : [Color(white: 0.22), Color(white: 0.14)], startPoint: .top, endPoint: .bottom))
                    .overlay { RoundedRectangle(cornerRadius: rubber ? 7 : 5).strokeBorder(on ? Color.accentColor : .white.opacity(0.14), lineWidth: on ? 2 : 1) }
                if letter {
                    HStack(spacing: 2) {
                        Text(k.main).font(.system(size: 17, weight: .bold))
                        if words {
                            VStack(alignment: .trailing, spacing: 2) {
                                Text(k.red).foregroundStyle(Color(red: 1, green: 0.35, blue: 0.3)).font(.system(size: k.red.count > 2 ? 8 : 12, weight: .bold))
                                Text(k.word).font(.system(size: 8, weight: .bold))
                            }.frame(maxWidth: .infinity, alignment: .trailing)
                        }
                    }.padding(.horizontal, 7)
                } else {
                    VStack(spacing: 1) {
                        if model.family == .ql, !k.red.isEmpty { Text(k.red).font(.system(size: 10)) }
                        Text(k.main).font(.system(size: model.family == .ql && k.main.count == 1 ? 13 : 9, weight: .bold)).multilineTextAlignment(.center)
                            .foregroundStyle(k.key == "symbol shift" || k.key == "shift" && model.family == .zx81 ? Color(red: 1, green: 0.4, blue: 0.35) : .white)
                        if model.family == .zx81 { Text(k.red.trimmingCharacters(in: .whitespaces)).font(.system(size: 8, weight: .bold)).foregroundStyle(Color(red: 1, green: 0.35, blue: 0.3)) }
                    }.padding(2)
                }
            }
            .lineLimit(k.main.contains(" ") && !letter ? 2 : 1).minimumScaleFactor(0.6)
            .foregroundStyle(.white)
            if model.family != .ql && model.id != "zx80" { Text(k.below).foregroundStyle(model.family == .spectrum ? Color(red: 1, green: 0.35, blue: 0.3) : .white.opacity(0.8)).font(.system(size: 8, weight: .semibold)).frame(height: 10) }
        }
        .frame(width: size * k.width + 5 * (k.width - 1), height: tall)
        .offset(y: down == k.key ? 1 : 0)
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { _ in press(k) }.onEnded { _ in release(k) })
        .accessibilityElement()
        .accessibilityLabel([k.main.isEmpty ? "Space" : k.main, k.word, k.red].filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }.joined(separator: ", "))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { press(k); release(k) }
    }
    /// The colours' names are in their colours.
    private static func colour(_ s: String) -> Color? {
        ["BLUE": Color(red: 0.35, green: 0.5, blue: 1), "RED": .red, "MAGENTA": Color(red: 1, green: 0.3, blue: 1), "GREEN": .green, "CYAN": .cyan, "YELLOW": .yellow, "WHITE": .white, "BLACK": .gray][s]
    }
}
