import SinclairKit
import SwiftUI

/// What's plugged into the machine in front. The core says what there is for
/// each model, so there's nothing here to change when it learns another.
struct HardwareView: View {
    struct Choice: Identifiable, Equatable { var id: String, name: String }
    struct Option: Identifiable, Equatable {
        var id: String, name: String, about: String, kind: String, choices: [Choice], value: String, on: Bool, enabled: Bool
        init(_ d: JSON) {
            id = d["id"] as? String ?? ""; name = d["name"] as? String ?? ""; about = d["about"] as? String ?? ""; kind = d["kind"] as? String ?? "switch"
            choices = (d["choices"] as? [JSON] ?? []).map { Choice(id: $0["id"].map { "\($0)" } ?? "", name: $0["name"] as? String ?? "") }
            value = d["value"].flatMap { $0 is NSNull ? nil : "\($0)" } ?? ""
            on = d["value"] as? Bool ?? false
            enabled = d["enabled"] as? Bool ?? true
        }
    }
    @State private var fleet = Fleet.shared
    @State private var options: [Option] = []
    private var machine: Machine { fleet.front }

    var body: some View {
        Form {
            Section {
                Picker("Computer", selection: Binding(get: { machine.model.id }, set: { if machine.isOn { machine.change(to: $0) } else { fleet.new(model: $0) } })) { ForEach(Model.all) { Text("\($0.name) (\(String($0.year)))").tag($0.id) } }
                Text(machine.model.about).foregroundStyle(.secondary)
            }
            if !machine.isOn {
                Section { LabeledContent("Switch it on to see what can be plugged in.") { Button("Switch On") { fleet.new() } } }
            } else if options.isEmpty {
                Section { Text("Nothing plugs into this one.").foregroundStyle(.secondary) }
            }
            ForEach(["choice", "switch", "rom"], id: \.self) { kind in
                let l = options.filter { $0.kind == kind }
                if !l.isEmpty { Section(kind == "choice" ? "Fitted" : kind == "switch" ? "Plugged In" : "ROMs") { ForEach(l) { row($0) } } }
            }
            Section { Text("Some changes switch the computer off and on again. Each model remembers what was fitted to it last.").font(.callout).foregroundStyle(.secondary) }
        }
        .formStyle(.grouped)
        .frame(minWidth: 500, minHeight: 360)
        .navigationTitle("Hardware")
        .navigationSubtitle(machine.isOn ? machine.title : "Nothing’s switched on")
        .task(id: "\(machine.id) \(machine.hardwareNumber) \(machine.isOn)") {
            guard let h = machine.host, let l = try? await h.answer({ Box($0.list("options_fitted")) }).value else { return options = [] }
            options = l.map(Option.init)
        }
    }

    @ViewBuilder private func row(_ o: Option) -> some View {
        switch o.kind {
        case "choice":
            Picker(selection: Binding(get: { o.value }, set: { v in machine.fit(o.id, Int(v) != nil && !o.choices.contains { Int($0.id) == nil } ? Int(v)! : v) })) {
                ForEach(o.choices) { Text($0.name).tag($0.id) }
            } label: { Text(o.name); Text(o.about) }.disabled(!o.enabled)
        case "rom":
            LabeledContent {
                HStack {
                    if o.on { Button("Take Out") { machine.fit(o.id, "") } }
                    Button(o.on ? "Change…" : "Choose…") { choose(o) }
                }
            } label: { Text(o.name); Text(o.on ? ((AppSettings.shared.fitted[machine.model.id]?[o.id] as? NSString)?.lastPathComponent ?? "Fitted") : o.about) }.disabled(!o.enabled)
        default:
            Toggle(isOn: Binding(get: { o.on }, set: { machine.fit(o.id, $0) })) { Text(o.name); Text(o.about) }.disabled(!o.enabled)
        }
    }

    private func choose(_ o: Option) {
        let p = NSOpenPanel()
        p.message = "Choose a ROM file for \(o.name)"
        guard p.runModal() == .OK, let u = p.url else { return }
        // (Kept here, so it's still there if the file's tidied away.)
        let to = AppSettings.folder("ROMs").appendingPathComponent(u.lastPathComponent)
        do {
            if to.standardizedFileURL != u.standardizedFileURL {
                try? FileManager.default.removeItem(at: to)
                try FileManager.default.copyItem(at: u, to: to)
            }
            machine.fit(o.id, to.path)
        } catch { machine.error = error.localizedDescription }
    }
}
