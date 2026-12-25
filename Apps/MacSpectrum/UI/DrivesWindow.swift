import SinclairKit
import SwiftUI
import UniformTypeIdentifiers

/// What's on the discs and Microdrive cartridges: files to look at, copy out and add.
struct DrivesWindow: View {
    @State private var fleet = Fleet.shared
    var body: some View { Drives(machine: fleet.front).id(fleet.front.id) }
}

private struct Drives: View {
    struct File: Identifiable, Hashable {
        var name: String, size: Int, kind: String, detail: String, isProgram: Bool
        var id: String { name }
        init(_ d: JSON) {
            name = d["name"] as? String ?? ""; size = d["bytes"] as? Int ?? d["size"] as? Int ?? 0; kind = d["type"] as? String ?? ""
            isProgram = d["kind"] as? Int == 0
            let first = d["first"] as? Int
            detail = isProgram ? first.flatMap { $0 < 0x8000 ? "from line \($0)" : nil } ?? "" : d["kind"] as? Int == 3 ? first.map { "at $" + hex4(UInt32($0)) } ?? "" : ""
        }
    }
    let machine: Machine
    @State private var drive = 0
    @State private var files: [File] = []
    @State private var info: JSON?
    @State private var selection: Set<String> = []
    @State private var error: String?
    @State private var reading: (name: String, text: String)?
    @State private var renaming: File?
    @State private var newName = ""

    private var chosen: [File] { files.filter { selection.contains($0.id) } }

    var body: some View {
        Group {
            if let info { contents(info) } else {
                ContentUnavailableView {
                    Label("\(machine.driveName(drive))’s empty", systemImage: "opticaldiscdrive")
                } description: { Text(machine.isOn ? "Drag a disc or cartridge image here, or start with a blank one." : "Switch a computer on first.") } actions: {
                    Button("Put Something In…") { machine.insertDrive(drive) }
                    Button("New Blank…") { machine.newDisc(drive) }
                }.disabled(!machine.isOn)
            }
        }
        .frame(minWidth: 620, minHeight: 380)
        .navigationTitle(machine.model.id == "plus3" ? "Discs" : "Drives")
        .navigationSubtitle(machine.isOn ? "\(machine.title)\(machine.drives[drive].map { ": \($0.title)" } ?? "")" : "Nothing’s switched on")
        .toolbar {
            ToolbarItem(placement: .principal) { Picker("Drive", selection: $drive) { ForEach(0..<2) { Text(machine.driveName($0)).tag($0) } }.pickerStyle(.segmented) }
            ToolbarItemGroup {
                Button { for f in chosen { extract(f) } } label: { Label("Copy to the Mac…", systemImage: "square.and.arrow.up") }.disabled(chosen.isEmpty).help("Save a copy of this file")
                Button { for f in chosen { ask("delete", ["name": f.name]) } } label: { Label("Delete", systemImage: "trash") }.disabled(chosen.isEmpty).help("Delete it from the disc")
                Button { machine.eject(drive) } label: { Label("Eject", systemImage: "eject") }.disabled(info == nil).help("Take it out")
            }
        }
        .dropDestination(for: URL.self) { u, _ in _ = drop(u) }
        .sheet(isPresented: Binding(get: { reading != nil }, set: { if !$0 { reading = nil } })) { TextSheet(title: reading?.name ?? "", text: reading?.text ?? "") }
        .alert("Rename “\(renaming?.name ?? "")”", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Name", text: $newName)
            Button("Rename") { if let f = renaming { ask("rename", ["name": f.name, "to": newName]) } }
            Button("Cancel", role: .cancel) {}
        }
        .alert("Drives", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) { Button("OK") {} } message: { Text(error ?? "") }
        .task(id: "\(machine.mediaNumber) \(drive) \(machine.isOn)") { await load() }
    }

    private func contents(_ info: JSON) -> some View {
        VStack(spacing: 0) {
            Table(of: File.self, selection: $selection) {
                TableColumn("Name") { f in Label(f.name, systemImage: f.isProgram ? "text.alignleft" : f.kind.lowercased().contains("code") ? "cpu" : "doc") }.width(min: 140, ideal: 200)
                TableColumn("Kind") { f in Text(f.kind.prefix(1).uppercased() + f.kind.dropFirst()).foregroundStyle(.secondary) }.width(min: 70, ideal: 110)
                TableColumn("Size") { f in Text("\(f.size)").monospacedDigit().foregroundStyle(.secondary) }.width(60)
                TableColumn("Loads") { f in Text(f.detail).foregroundStyle(.secondary) }.width(min: 60, ideal: 120)
            } rows: {
                ForEach(files) { f in TableRow(f).itemProvider { provider(f) } }
            }
            .contextMenu(forSelectionType: String.self) { ids in
                if let f = files.first(where: { ids.contains($0.id) }) {
                    Button("Read It") { read(f) }
                    Button("Copy to the Mac…") { extract(f) }
                    Button("Rename…") { newName = f.name; renaming = f }
                    Divider()
                    Button("Delete", role: .destructive) { ask("delete", ["name": f.name]) }
                }
            } primaryAction: { ids in if let f = files.first(where: { ids.contains($0.id) }) { read(f) } }
            .overlay { if files.isEmpty { ContentUnavailableView("No files", systemImage: "doc", description: Text("Drag files here to put them on it. (Some games’ discs are in a form of their own, and show nothing.)")) } }
            Divider()
            HStack {
                Text([info["title"] as? String, (info["free"] as? Int).map { "\($0 / 1024)K free" }].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: " · ")).foregroundStyle(.secondary)
                Spacer()
                Toggle("Write-protected", isOn: Binding(get: { info["protected"] as? Bool ?? false }, set: { ask("protect", ["on": $0]) }))
            }.font(.callout).padding(10)
        }
    }

    private func load() async {
        let d = drive
        guard let h = machine.host, let v = try? await h.answer({ s in Box((try? s.command("disc", ["drive": d])) as? JSON) }).value else { (files, info) = ([], nil); return }
        info = v
        files = (v["files"] as? [JSON] ?? []).map(File.init)
        selection = selection.filter { s in files.contains { $0.id == s } }
    }
    @discardableResult
    private func ask(_ what: String, _ a: JSON = [:]) -> Any? {
        do {
            guard let h = machine.host else { return nil }
            let d = drive
            let r = try h.ask { Box(try $0.command("disc", a.merging(["do": what, "drive": d]) { x, _ in x })) }.value
            Task { await load() }
            return r
        } catch { self.error = error.localizedDescription; return nil }
    }
    private func read(_ f: File) {
        guard f.isProgram else { error = "“\(f.name)” isn’t BASIC. Copy it to the Mac to look at it."; return }
        let u = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).bas")
        defer { try? FileManager.default.removeItem(at: u) }
        if ask("extract", ["name": f.name, "path": u.path]) != nil, let t = try? String(contentsOf: u, encoding: .utf8) { reading = (f.name, t) }
    }
    /// A program comes out as text.
    private static func fileName(_ f: File) -> String { f.name.replacingOccurrences(of: "/", with: "-") + (f.isProgram && !f.name.contains(".") ? ".bas" : "") }
    private func extract(_ f: File) {
        let p = NSSavePanel()
        p.nameFieldStringValue = Self.fileName(f)
        guard p.runModal() == .OK, let u = p.url else { return }
        ask("extract", ["name": f.name, "path": u.path])
    }
    /// For dragging to the Finder.
    private func provider(_ f: File) -> NSItemProvider {
        let i = NSItemProvider(), h = machine.host, d = drive
        i.suggestedName = Self.fileName(f)
        i.registerFileRepresentation(forTypeIdentifier: UTType.data.identifier, visibility: .all) { done in
            let u = FileManager.default.temporaryDirectory.appendingPathComponent(Self.fileName(f))
            guard let h else { done(nil, false, nil); return nil }
            h.send { s in
                do { _ = try s.command("disc", ["do": "extract", "drive": d, "name": f.name, "path": u.path]); done(u, false, nil) } catch { done(nil, false, error) }
            }
            return nil
        }
        return i
    }
    private func drop(_ urls: [URL]) -> Bool {
        for u in urls {
            if Machine.driveTypes.contains(u.pathExtension.lowercased()) { machine.insert(u, drive: drive) } else if info != nil { ask("add", ["path": u.path]) } else { return false }
        }
        return true
    }
}

struct TextSheet: View {
    let title: String, text: String
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.title3.bold())
            ScrollView { Text(text).font(.system(size: 12, design: .monospaced)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(8) }
                .background(Color(nsColor: .textBackgroundColor)).clipShape(RoundedRectangle(cornerRadius: 6))
            HStack {
                Button("Copy") { NSPasteboard.general.clearContents(); NSPasteboard.general.setString(text, forType: .string) }
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
        }.padding(18).frame(width: 640, height: 480)
    }
}
