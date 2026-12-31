import SinclairKit
import CGtk
import Foundation

/// What's on the discs and Microdrive cartridges: files to look at, copy out and add.
@MainActor
enum DrivesWindow {
    private struct File: Equatable {
        var name: String, size: Int, kind: String, detail: String, isProgram: Bool
        init(_ d: JSON) {
            name = d["name"] as? String ?? ""; size = d["bytes"] as? Int ?? d["size"] as? Int ?? 0; kind = d["type"] as? String ?? ""
            isProgram = d["kind"] as? Int == 0
            let first = d["first"] as? Int
            detail = isProgram ? first.flatMap { $0 < 0x8000 ? "from line \($0)" : nil } ?? "" : d["kind"] as? Int == 3 ? first.map { "at $" + hex4(UInt32($0)) } ?? "" : ""
        }
        /// A program comes out as text.
        var fileName: String { name.replacingOccurrences(of: "/", with: "-") + (isProgram && !name.contains(".") ? ".bas" : "") }
    }

    static func make() -> Window {
        let bar = HeaderBar(), w = Window(title: "Drives", width: 720, height: 480)
        w.minimumSize(width: 620, height: 380)
        w.content = ToolbarView(content: aboutFront { drives($0, w, bar) }).top(bar)
        return w
    }

    private static func drives(_ m: Machine, _ w: Window, _ bar: HeaderBar) -> Widget {
        var drive = 0, files: [File] = [], info: JSON?, show: @MainActor () -> Void = {}
        let table = Table(selection: .multiple)
        var chosen: [File] { table.selectedRows.sorted().compactMap { files.indices.contains($0) ? files[$0] : nil } }

        func load() {
            let d = drive
            Task { @MainActor in
                let v = (try? await m.host?.answer { s in Handed((try? s.command("disc", ["drive": d])) as? JSON) })?.value
                guard d == drive else { return }
                info = v
                let new = (v?["files"] as? [JSON] ?? []).map(File.init)
                if new != files {
                    let kept = Set(chosen.map(\.name))
                    files = new
                    table.reload(count: files.count)
                    table.select(Set(files.indices.filter { kept.contains(files[$0].name) }))
                }
                show()
            }
        }
        @discardableResult
        func ask(_ what: String, _ a: JSON = [:]) -> Any? {
            do {
                guard let h = m.host else { return nil }
                let d = drive
                let r = try h.ask { Handed(try $0.command("disc", a.merging(["do": what, "drive": d]) { x, _ in x })) }.value
                load()
                return r
            } catch { Ask.tell("Drives", error.localizedDescription); return nil }
        }
        func read(_ f: File) {
            guard f.isProgram else { return Ask.tell("Drives", "“\(f.name)” isn’t BASIC. Copy it to the computer to look at it.") }
            let u = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).bas")
            defer { try? FileManager.default.removeItem(at: u) }
            if ask("extract", ["name": f.name, "path": u.path]) != nil, let t = try? String(contentsOf: u, encoding: .utf8) { text(f.name, t, over: w) }
        }
        func extract(_ all: [File]) {
            // (One panel after another, as they don't wait here.)
            guard let f = all.first else { return }
            Platform.save(as: f.fileName) { u in ask("extract", ["name": f.name, "path": u.path]); extract(Array(all.dropFirst())) }
        }
        func delete(_ all: [File]) { for f in all { ask("delete", ["name": f.name]) } }

        table.column("Name", expand: true) { files[$0].name }
        table.column("Kind", width: 130) { let k = files[$0].kind; return k.prefix(1).uppercased() + k.dropFirst() }
        table.column("Size", width: 80, alignRight: true) { "\(files[$0].size)" }
        table.column("Loads", width: 130) { files[$0].detail }
        table.onActivate { if files.indices.contains($0) { read(files[$0]) } }
        table.onContextClick { x, y in
            guard let f = chosen.first else { return }
            contextMenu(table, x, y, [("Read It", { read(f) }), ("Copy to the Computer…", { extract([f]) }),
                                      ("Rename…", { Ask.words("Rename “\(f.name)”", nil, f.name, "_Rename") { ask("rename", ["name": f.name, "to": $0]) } }), ("", nil), ("Delete", { delete([f]) })])
        }
        // For dragging to Files.
        table.add(DragSource { _, _ in
            guard let h = m.host, !chosen.isEmpty else { return nil }
            let d = drive, folder = FileManager.default.temporaryDirectory.appendingPathComponent("MacSpectrum Drag \(getpid())")
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let all = chosen.map { ($0.name, folder.appendingPathComponent($0.fileName)) }
            return try? h.ask { s in for (n, u) in all { _ = try s.command("disc", ["do": "extract", "drive": d, "name": n, "path": u.path]) }; return all.map(\.1) }
        })

        let none = StatusPage(icon: "text-x-generic-symbolic", title: "No files", description: "Drag files here to put them on it. (Some games’ discs are in a form of their own, and show nothing.)").compact().canTarget(false)
        let about = Label("", style: "dim-label").xalign(0).ellipsize().expand(horizontal: true)
        var setting = false
        let protected = CheckButton("Write-protected") { if !setting { ask("protect", ["on": $0]) } }
        let full = Box(.vertical) { Overlay(ScrolledWindow(table).expand()) { none }; Separator(); Box(.horizontal, spacing: 12) { about; protected }.margin(10) }
        let empty = StatusPage(icon: "media-floppy-symbolic", title: "", child: Box(.horizontal, spacing: 10) {
            Button("Put Something In…") { m.insertDrive(drive) }.style("pill")
            Button("New Blank…") { m.newDisc(drive) }.style("pill")
        }.align(horizontal: GTK_ALIGN_CENTER))
        let pages = Stack().add(full, name: "full").add(empty, name: "empty").expand()

        let out = Button(icon: "document-save-as-symbolic") { extract(chosen) }.tooltip("Save a copy of this file").accessibleLabel("Copy to the Computer…")
        let trash = Button(icon: "user-trash-symbolic") { delete(chosen) }.tooltip("Delete it from the disc").accessibleLabel("Delete")
        let eject = Button(icon: "media-eject-symbolic") { m.eject(drive) }.tooltip("Take it out").accessibleLabel("Eject")
        let which = Bin(), title = Label("", style: "caption", "dim-label").ellipsize(), left = Box(.horizontal, spacing: 6) { title }, right = Box(.horizontal, spacing: 6) { out; trash; eject }
        bar.title = which
        bar.start(left)
        bar.end(right)
        // (Another machine's come forward: these are about the last one.)
        pages.onDestroy { for b in [left, right] { adw_header_bar_remove(cast(bar.widget), b.widget) } }

        func picked() { out.isEnabled = !chosen.isEmpty; trash.isEnabled = !chosen.isEmpty }
        show = {
            pages.visible = info == nil ? "empty" : "full"
            empty.title = "\(m.driveName(drive))’s empty"
            empty.detail = m.isOn ? "Drag a disc or cartridge image here, or start with a blank one." : "Switch a computer on first."
            empty.isEnabled = m.isOn
            none.isVisible = files.isEmpty
            about.text = [info?["title"] as? String, (info?["free"] as? Int).map { "\($0 / 1024)K free" }].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: " · ")
            setting = true
            protected.isOn = info?["protected"] as? Bool ?? false
            setting = false
            eject.isEnabled = info != nil
            picked()
        }
        table.onSelectionChanged { _ in picked() }
        pages.track { _ = (m.mediaNumber, m.isOn); MainLoop.after(0) { load() } }
        pages.track {
            which.child = ToggleGroup([m.driveName(0), m.driveName(1)], selected: drive) { drive = $0; load() }
            w.title = m.model.id == "plus3" ? "Discs" : "Drives"
            title.text = m.isOn ? "\(m.title)" : "Nothing’s switched on"
        }
        pages.onDropFiles { urls, _, _ in
            for u in urls {
                if Machine.driveTypes.contains(u.pathExtension.lowercased()) { m.insert(u, drive: drive) } else if info != nil { ask("add", ["path": u.path]) } else { return false }
            }
            return true
        }
        show()
        return pages
    }

    static func text(_ title: String, _ words: String, over w: Window) {
        let copy = Button("Copy") { Clipboard.setText(words) }
        let v = TextView(text: words, editable: false, monospace: true).margin(10)
        Dialog(title: title, content: ToolbarView(content: ScrolledWindow(v).expand()).top(HeaderBar().start(copy)), width: 640, height: 480).present(over: w)
    }
}
