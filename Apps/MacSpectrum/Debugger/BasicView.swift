import SinclairKit
import SwiftUI

/// The BASIC program: to watch as it runs, with breakpoints on its lines, or
/// to change in a proper editor.
struct BasicView: View {
    let machine: Machine
    let d: DebuggerModel
    @State private var editing = false
    @State private var text = ""
    @State private var condition: Int?
    @State private var asked = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(d.basicLine > 0 ? "Running line \(d.basicLine)\(d.statement.map { $0 > 1 ? ", statement \($0)" : "" } ?? "")" : d.basic.isEmpty ? "No program" : "\(d.basic.count) line\(d.basic.count == 1 ? "" : "s")").foregroundStyle(.secondary)
                Spacer()
                if editing {
                    Button("Cancel") { editing = false }
                    Button("Put It In") { send(run: false) }.help("Make this the computer’s program")
                    Button("Run") { send(run: true) }.keyboardShortcut("r", modifiers: [.command, .control]).buttonStyle(.borderedProminent).help("Put it in and run it")
                } else {
                    Button("Edit") { text = d.basic.map { "\($0.number) \($0.text)" }.joined(separator: "\n"); editing = true }.help("Change the program here")
                }
            }.padding(8)
            Divider()
            if editing {
                TextEditor(text: $text).font(.system(size: 13, design: .monospaced)).autocorrectionDisabled().scrollContentBackground(.hidden)
            } else { listing }
        }
        .background(Color(nsColor: .textBackgroundColor))
        .alert("Stop at line \(condition ?? 0) only if", isPresented: Binding(get: { condition != nil }, set: { if !$0 { condition = nil } })) {
            TextField("Condition", text: $asked, prompt: Text("[$5C78] > 100"))
            Button("Set") { if let n = condition { d.run("add_breakpoint", ["kind": "basic", "line": n, "condition": asked]) } }
            Button("Cancel", role: .cancel) {}
        } message: { Text("An expression of registers, symbols and memory.") }
    }

    private var listing: some View {
        let stops = Set(d.breakpoints.filter { $0.kind == "basic" && $0.enabled }.map { Int($0.address) })
        return ScrollViewReader { r in
            List(d.basic) { l in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Button { d.toggle(line: l.number) } label: {
                        ZStack {
                            if stops.contains(l.number) { Circle().fill(.red) }
                            if d.basicLine == l.number { Image(systemName: "arrowtriangle.right.fill").font(.system(size: 9)).foregroundStyle(stops.contains(l.number) ? .white : Color.accentColor) }
                        }.frame(width: 14, height: 14).contentShape(Rectangle())
                    }.buttonStyle(.plain).accessibilityLabel(stops.contains(l.number) ? "Don’t stop at line \(l.number)" : "Stop at line \(l.number)")
                    Text("\(l.number)").foregroundStyle(.secondary).frame(width: 44, alignment: .trailing)
                    Text(l.text).textSelection(.enabled)
                }
                .font(.system(size: 12, design: .monospaced))
                .listRowBackground(d.basicLine == l.number ? Color.accentColor.opacity(0.18) : .clear)
                .listRowSeparator(.hidden)
                .contextMenu {
                    Button(stops.contains(l.number) ? "Don’t Stop Here" : "Stop Here") { d.toggle(line: l.number) }
                    Button("Stop Here Only If…") { asked = ""; condition = l.number }
                    Button("Log Instead of Stopping") { d.run("add_breakpoint", ["kind": "basic", "line": l.number, "log": "line \(l.number)"]) }
                }
            }
            .onChange(of: d.basicLine) { if machine.paused, d.basicLine > 0 { r.scrollTo(d.basicLine, anchor: .center) } }
        }
        .overlay { if d.basic.isEmpty { ContentUnavailableView("No program", systemImage: "text.alignleft", description: Text("Type one on the computer, load one, or write one here with Edit.")) } }
    }

    private func send(run: Bool) {
        guard let h = machine.host else { return }
        let t = text
        do {
            _ = try h.ask { try $0.command("set_listing", ["text": t, "run": run, "restart": true]) }
            editing = false
            machine.resume()
            if run { Windows.openMachine(machine) }
        } catch { d.error = error.localizedDescription }
    }
}

/// Beside it: its variables, what's being watched, and stopping on errors.
struct BasicSide: View {
    @Bindable var d: DebuggerModel
    @State private var new = ""

    var body: some View {
        VSplitView {
            Table(d.variables) {
                TableColumn("Variable") { v in Text(v.name).monospaced() }.width(min: 60, ideal: 90)
                TableColumn("Value") { v in Text(v.value).monospaced().lineLimit(1).help("\(v.kind), at $\(hex4(v.address))") }.width(min: 80, ideal: 150)
            }
            .contextMenu(forSelectionType: String.self) { ids in
                if let v = d.variables.first(where: { ids.contains($0.id) }) {
                    Button("Watch") { d.watches.append(.init(text: v.name)); d.refresh() }
                    Button("Show in Memory") { d.memoryTop = v.address & ~15 }
                }
            }
            .overlay { if d.variables.isEmpty { ContentUnavailableView("No variables", systemImage: "x.squareroot", description: Text("They appear as the program makes them.")) } }
            .frame(minHeight: 160, maxHeight: .infinity)
            VStack(alignment: .leading, spacing: 8) {
                Toggle("Stop when there’s an error", isOn: $d.stopsOnErrors)
                Text("Watches").font(.headline)
                ForEach(d.watches) { w in
                    HStack {
                        Text(w.text).monospaced()
                        Spacer()
                        Text(w.value).monospaced().lineLimit(1)
                        Button { d.watches.removeAll { $0.id == w.id } } label: { Image(systemName: "minus.circle") }.buttonStyle(.plain).foregroundStyle(.secondary).accessibilityLabel("Stop watching \(w.text)")
                    }
                }
                TextField("Watch", text: $new, prompt: Text("A variable, or an expression such as w[$5C53]")).labelsHidden().onSubmit {
                    if !new.isEmpty { d.watches.append(.init(text: new)); new = ""; d.refresh() }
                }
                Spacer(minLength: 0)
            }
            .padding(12)
            .frame(minHeight: 130, idealHeight: 200, maxHeight: .infinity)
        }
    }
}
