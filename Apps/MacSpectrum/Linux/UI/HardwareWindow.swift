import SinclairKit
import CGtk
import Foundation

/// What's plugged into the machine in front. The core says what there is for
/// each model, so there's nothing here to change when it learns another.
@MainActor
enum HardwareWindow {
    private struct Option: Equatable {
        var id: String, name: String, about: String, kind: String, choices: [[String]], value: String, on: Bool, enabled: Bool
        init(_ d: JSON) {
            id = d["id"] as? String ?? ""; name = d["name"] as? String ?? ""; about = (d["about"] as? String ?? "").replacingOccurrences(of: "The Mac’s", with: "The \(Platform.computer)’s"); kind = d["kind"] as? String ?? "switch"
            choices = (d["choices"] as? [JSON] ?? []).map { [$0["id"].map { "\($0)" } ?? "", $0["name"] as? String ?? ""] }
            value = d["value"].flatMap { $0 is NSNull ? nil : "\($0)" } ?? ""
            on = d["value"] as? Bool ?? false
            enabled = d["enabled"] as? Bool ?? true
        }
        /// Whether it'd be drawn as another was, but for how it's set.
        func looks(like o: Option) -> Bool { (id, name, about, kind) == (o.id, o.name, o.about, o.kind) && choices == o.choices && (kind != "rom" || on == o.on && value == o.value) }
    }

    static func make() -> Window {
        let title = WindowTitle("Hardware")
        let w = toolWindow("Hardware", 580, 680, header: HeaderBar(title: title), aboutFront { page($0, title) })
        w.minimumSize(width: 500, height: 360)
        return w
    }

    private static func page(_ m: Machine, _ title: WindowTitle) -> Widget {
        let all = Model.all, bin = Bin().expand()
        var shown: [Option]?, model = "", wasOn = false
        /// How each is set, to keep up with.
        var setters: [(Option) -> Void] = []

        func fill(_ l: [Option]) {
            if let shown, model == m.model.id, wasOn == m.isOn, shown.count == l.count, zip(shown, l).allSatisfy({ $0.looks(like: $1) }) {
                for (s, o) in zip(setters, l) { s(o) }
                return
            }
            (shown, model, wasOn, setters) = (l, m.model.id, m.isOn, [])
            let computer = ComboRow("Computer", items: all.map { "\($0.name) (\(String($0.year)))" }, selected: all.firstIndex(of: m.model) ?? 0) { i in
                guard all[i] != m.model else { return }
                // (Once the list has gone.)
                MainLoop.after(0.1) { if m.isOn { m.change(to: all[i].id) } else { Fleet.shared.new(model: all[i].id) } }
            }
            linux_preferences_combo_row_full_labels(cast(computer.widget))
            let rows = ["choice", "switch", "rom"].map { k in l.enumerated().filter { $0.element.kind == k } }
            setters = l.map { _ in { _ in } }
            bin.child = PreferencesPage {
                PreferencesGroup(description: m.model.about) { computer }
                if !m.isOn {
                    PreferencesGroup { ActionRow("Switch it on to see what can be plugged in.").suffix(Button("Switch On") { Fleet.shared.new() }.align(vertical: GTK_ALIGN_CENTER)) }
                } else if l.isEmpty {
                    PreferencesGroup { ActionRow("Nothing plugs into this one.") }
                }
                for (r, name) in zip(rows, ["Fitted", "Plugged In", "ROMs"]) where !r.isEmpty {
                    PreferencesGroup(title: name) { for (i, o) in r { row(m, o) { setters[i] = $0 } } }
                }
                PreferencesGroup(description: "Some changes switch the computer off and on again. Each model remembers what was fitted to it last.")
            }
        }
        bin.track {
            _ = (m.hardwareNumber, m.isOn, m.model)
            title.subtitle = m.isOn ? m.title : "Nothing’s switched on"
            Task { @MainActor in
                let l = try? await m.host?.answer { Handed($0.list("options_fitted")) }
                fill((l?.value ?? []).map(Option.init))
            }
        }
        return bin
    }

    private static func row(_ m: Machine, _ o: Option, _ keeps: (@escaping (Option) -> Void) -> Void) -> Widget {
        var now = o
        switch o.kind {
        case "choice":
            let r = ComboRow(o.name, subtitle: o.about, items: o.choices.map { $0[1] }, selected: o.choices.firstIndex { $0[0] == o.value } ?? 0) { i in
                let v = o.choices[i][0]
                guard v != now.value else { return }
                now.value = v
                m.fit(o.id, Int(v) != nil && !o.choices.contains { Int($0[0]) == nil } ? Int(v)! : v)
            }
            linux_preferences_combo_row_full_labels(cast(r.widget))
            r.isEnabled = o.enabled
            keeps { new in now = new; r.selected = o.choices.firstIndex { $0[0] == new.value } ?? 0; r.isEnabled = new.enabled }
            return r
        case "rom":
            let path = AppSettings.shared.fitted[m.model.id]?[o.id] as? String
            let r = ActionRow(o.name, subtitle: o.on ? path.map { ($0 as NSString).lastPathComponent } ?? "Fitted" : o.about)
            if o.on { r.suffix(Button("Take Out") { m.fit(o.id, "") }.align(vertical: GTK_ALIGN_CENTER)) }
            r.suffix(Button(o.on ? "Change…" : "Choose…") { choose(m, o) }.align(vertical: GTK_ALIGN_CENTER))
            r.isEnabled = o.enabled
            keeps { r.isEnabled = $0.enabled }
            return r
        default:
            let r = SwitchRow(o.name, subtitle: o.about, isOn: o.on) { on in if on != now.on { now.on = on; m.fit(o.id, on) } }
            r.isEnabled = o.enabled
            keeps { new in now = new; r.isOn = new.on; r.isEnabled = new.enabled }
            return r
        }
    }

    private static func choose(_ m: Machine, _ o: Option) {
        Platform.choose([], "Choose a ROM file for \(o.name)") { u in
            // (Kept here, so it's still there if the file's tidied away.)
            let to = AppSettings.folder("ROMs").appendingPathComponent(u.lastPathComponent)
            do {
                if to.standardizedFileURL != u.standardizedFileURL {
                    try? FileManager.default.removeItem(at: to)
                    try FileManager.default.copyItem(at: u, to: to)
                }
                m.fit(o.id, to.path)
            } catch { m.error = error.localizedDescription }
        }
    }
}
