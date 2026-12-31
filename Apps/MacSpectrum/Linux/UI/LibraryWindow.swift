import SinclairKit
import CGtk
import Foundation

@MainActor
enum LibraryWindow {
    private static var library: GameLibrary { .shared }
    enum Shelf: String, CaseIterable { case classics = "Classics", included = "Included", games = "My Games" }

    static func make() -> Window { make(library.games.isEmpty ? .classics : .games) }
    static func make(_ first: Shelf) -> Window {
        var search = "", shelf = first
        let body = Box(.vertical, spacing: 20).margin(24), scroller = ScrolledWindow(body).expand()
        let toasts = ToastOverlay(scroller)
        func matches(_ s: String) -> Bool { search.isEmpty || s.localizedCaseInsensitiveContains(search) }
        func fill() {
            body.set {
                switch shelf {
                case .games: games(matches, searching: !search.isEmpty, choose, add)
                case .included: included(matches)
                case .classics: classics(matches, choose)
                }
            }
        }
        weak var tabs: ToggleGroup?
        func add(_ u: [URL]) {
            Task { @MainActor in
                let n = await library.add(u)
                if n > 0 { shelf = .games; tabs?.selected = 2; fill() }
                toasts.show(n == 0 ? "No new games there" : n == 1 ? "Added a game" : "Added \(n) games")
            }
        }
        func choose() {
            // (GTK asks for files or for a folder, and not for either.)
            Platform.chooseSeveral(Machine.mediaTypes, "Choose tapes, discs or programs", add)
        }
        let group = ToggleGroup(Shelf.allCases.map(\.rawValue), selected: Shelf.allCases.firstIndex(of: shelf)!) { shelf = Shelf.allCases[$0]; fill() }.accessibleLabel("Shelf")
        tabs = group
        let bar = HeaderBar(title: group)
        let plus = MenuButton(icon: "list-add-symbolic", menu: Menu(entries: [MenuItem("Add Games…", "win.add"), MenuItem("Add a Folder of Them…", "win.add-folder")])).tooltip("Add tapes and discs, or folders of them"), busy = Spinner()
        busy.track { busy.isVisible = library.adding }
        let find = SearchEntry(placeholder: "Search") { search = $0; fill() }
        bar.start(plus).start(busy).end(find)
        let w = toolWindow("Game Library", 980, 700, header: bar, toasts)
        w.minimumSize(width: 620, height: 440)
        w.action("add") { choose() }
        w.action("add-folder") { FileDialogs.chooseFolder(title: "Choose a folder of tapes, discs or programs") { if let u = $0 { add([u]) } } }
        body.track { _ = (library.games, library.recent); MainLoop.after(0) { fill() } }
        fill()
        scroller.onDropFiles { u, _, _ in add(u); return true }
        return w
    }

    // MARK: Shelves

    private static func wall(_ tiles: [Widget]) -> Widget {
        let f = FlowBox(spacing: 20, minColumns: 2, maxColumns: 12)
        gtk_flow_box_set_homogeneous(cast(f.widget), 1)
        f.set(tiles)
        return f.align(vertical: GTK_ALIGN_START)
    }
    private static func tile(_ title: String, _ detail: String, _ cover: Cover, _ play: @escaping () -> Void) -> Button {
        Button(child: Box(.vertical, spacing: 6) {
            cover
            Label(title, style: "heading").xalign(0).wrap().lines(2).ellipsize().maxWidthChars(18)
            Label(detail, style: "caption", "dim-label").xalign(0).ellipsize().maxWidthChars(18)
        }, play).style("flat", "tile").accessibleLabel(title).align(horizontal: GTK_ALIGN_START, vertical: GTK_ALIGN_START)
    }
    private static func heading(_ s: String, _ about: String) -> Widget {
        Box(.vertical, spacing: 6) { Label(s, style: "title-1").xalign(0); Label(about, style: "dim-label").xalign(0).wrap() }
    }

    @WidgetList private static func games(_ matches: (String) -> Bool, searching: Bool, _ choose: @escaping () -> Void, _ add: @escaping ([URL]) -> Void) -> [Widget] {
        if library.games.isEmpty {
            StatusPage(icon: "media-tape-symbolic", title: "No games yet", description: "Drag your tapes and discs here, or a folder of them: TAP, TZX, Z80, SNA, DSK, MDR, P, O, MDV and more, or ZIPs of them. They stay where they are. Drop a picture on a game to make it the cover.",
                       child: Button("Add Games…", choose).style("pill", "suggested-action").align(horizontal: GTK_ALIGN_CENTER)).expand()
        }
        let recent = Array(library.recent.prefix(5))
        if !recent.isEmpty, !searching, library.games.count > 5 {
            Label("Played Lately", style: "title-2").xalign(0)
            wall(recent.map { game($0, add) })
            Label("Everything", style: "title-2").xalign(0)
        }
        wall(library.games.filter { matches($0.title + " " + $0.kindName) }.map { game($0, add) })
    }
    private static func game(_ g: Game, _ add: @escaping ([URL]) -> Void) -> Widget {
        let resumes = Machine.hasResume(g.url)
        let b = tile(g.title, g.exists ? g.kindName : "Its file has moved", Cover(.of(g), size: 158, badge: resumes ? "▶" : nil, dim: !g.exists)) { if g.exists { Fleet.shared.current.play(g, resume: resumes) } }
        b.onContextClick { x, y in
            var l: [(String, (@MainActor () -> Void)?)] = []
            if resumes { l.append(("Resume", { Fleet.shared.current.play(g, resume: true) })) }
            if g.exists { l += [("Play from the Start", { Fleet.shared.current.play(g) }), ("Play in a New Window", { Fleet.shared.new().play(g) })] }
            l += [("", nil), ("Details…", { GameSheet.show(g) }), ("Choose Cover…", { Platform.choose(Platform.pictures) { u in if let i = Platform.image(at: u) { library.setCover(g, i) } } })]
            if library.cover(g) != nil { l.append(("Remove Cover", { library.setCover(g, nil) })) }
            l += [("Show in Files", { Platform.reveal(g.url) }), ("", nil), ("Remove from Library", { library.remove(g) })]
            contextMenu(b, x, y, l)
        }
        b.onDropFiles { u, _, _ in
            if let i = u.lazy.compactMap({ Platform.image(at: $0) }).first { library.setCover(g, i) } else { add(u) }
            return true
        }
        return b
    }

    @WidgetList private static func included(_ matches: (String) -> Bool) -> [Widget] {
        heading("Included", "Written for \(App.name), to play with and to take apart." + (Included.all.isEmpty ? " There are none in this build." : ""))
        wall(Included.all.filter { matches($0.title + $0.detail) }.map { p in
            let run = { if let u = p.url { Fleet.shared.current.play(Game(path: u.path, title: p.title, model: p.model)) } }
            let b = tile(p.title, p.detail, Cover(.drawn(title: p.title, detail: p.detail, hue: p.hue), size: 158, dim: p.url == nil), run).tooltip(p.about)
            b.onContextClick { x, y in
                var l: [(String, (@MainActor () -> Void)?)] = [("Run", run)]
                if p.file.hasSuffix(".asm") { l.append(("Run in the Debugger", { if let u = p.url { Fleet.shared.current.debug(u) } })) }
                l.append(("Save a Copy…", {
                    Platform.save(as: p.file) { u in
                        guard let from = p.url else { return }
                        do { try Data(contentsOf: from).write(to: u) } catch { Ask.tell("Save a Copy", error.localizedDescription) }
                    }
                }))
                contextMenu(b, x, y, l)
            }
            return b
        })
    }

    @WidgetList private static func classics(_ matches: (String) -> Bool, _ choose: @escaping () -> Void) -> [Widget] {
        heading("Sinclair Classics", "Twenty-five to look for in the loft. There are no games here: each lights up when you add your own copy of it.")
        wall(Classic.all.filter { matches("\($0.title) \($0.publisher) \($0.genre) \($0.machine)") }.map { c in
            let mine = library.owned(c)
            return tile(c.title, "\(c.publisher) · \(c.year) · \(c.machine)", Cover(mine.map { .of($0) } ?? .of(c), size: 158, badge: mine == nil ? nil : "✓", dim: mine == nil)) { show(c, choose) }
        })
    }

    private static func show(_ c: Classic, _ choose: @escaping () -> Void) {
        let mine = library.owned(c)
        let go = Button(mine == nil ? "Add My Copy…" : "Play").style("pill", "suggested-action").align(horizontal: GTK_ALIGN_START)
        let content = Box(.horizontal, spacing: 24) {
            Cover(mine.map { .of($0) } ?? .of(c), size: 220)
            Box(.vertical, spacing: 10) {
                Label(c.machine, style: "heading", "dim-label").xalign(0)
                Label(c.title, style: "title-1").xalign(0).wrap()
                Label("\(c.publisher) · \(c.year) · \(c.genre)", style: "dim-label").xalign(0).wrap()
                Label(c.blurb).xalign(0).wrap()
                if mine == nil { Label("Got the tape or disc? Add your own copy of it, as a file, and it’ll play from here.", style: "dim-label").xalign(0).wrap() }
                go
            }.expand(horizontal: true)
        }.margin(24)
        let d = Dialog(title: c.title, content: ToolbarView(content: content).top(HeaderBar(title: Label(""))), width: 640)
        go.onClicked { d.close(); if let mine { Fleet.shared.current.play(mine, resume: Machine.hasResume(mine.url)) } else { choose() } }
        d.defaultWidget(go)
        d.present(over: Windows.existing(.library))
    }
}

/// A game's details: how it's played, its own controls, and its last five saves.
@MainActor
enum GameSheet {
    @discardableResult
    static func show(_ g: Game, over: Widget? = nil) -> Dialog {
        var game = g, method = 0, typed = ""
        switch game.start { case .auto: method = 0; case .type(let t): (method, typed) = (1, t); case .insert: method = 2 }
        let type = EntryRow("Type, such as LOAD \"\"", text: typed) { typed = $0 }
        type.isVisible = method == 1
        let cancel = Button("Cancel"), save = Button("Save").style("suggested-action")
        func done() {
            game.start = method == 1 && !typed.isEmpty ? .type(typed) : method == 2 ? .insert : .auto
            GameLibrary.shared.update(game)
            InputCenter.shared.releaseKeys()
        }
        let saves = QuickSave.all(game.url), family = game.model.flatMap(Model.named)?.family ?? .spectrum
        let models: [(String?, String)] = [(nil, "Whichever suits it")] + Model.all.map { ($0.id, $0.name) }
        weak var sheet: Dialog?
        let page = PreferencesPage {
            PreferencesGroup { Cover(.of(game), size: 150).align(horizontal: GTK_ALIGN_CENTER) }
            PreferencesGroup {
                EntryRow("Title", text: game.title) { game.title = $0 }
                SettingsWindow.choice("Computer", nil, models, game.model) { game.model = $0 }
                ComboRow("Starts by", items: ["Itself", "Typing something", "Leaving it to me"], selected: method) { method = $0; type.isVisible = $0 == 1 }
                type
                EntryRow("Notes", text: game.notes ?? "") { game.notes = $0.isEmpty ? nil : $0 }
            }
            if !saves.isEmpty {
                PreferencesGroup(title: "Quick Saves") {
                    Box(.horizontal, spacing: 10) {
                        for q in saves {
                            Button(child: Box(.vertical, spacing: 4) {
                                if let i = q.image { ImageView(i).fit(GTK_CONTENT_FIT_CONTAIN).size(width: 104, height: 78) }
                                Label(q.date.formatted(date: .abbreviated, time: .shortened), style: "caption", "dim-label").wrap().centred()
                            }) { done(); sheet?.close(); let m = Fleet.shared.current; m.play(game); m.quickLoad(q) }.style("flat").tooltip("Carry on from here")
                        }
                    }
                }
            }
            for g in ControlsEditor.make(game.controls ?? GameControls(), family, { game.controls = $0.isEmpty ? nil : $0 }) { g }
            PreferencesGroup { Label(game.path, style: "caption", "dim-label").xalign(0).ellipsize(PANGO_ELLIPSIZE_MIDDLE).selectable().focusable(false) }
        }
        let d = Dialog(title: game.title, content: ToolbarView(content: page).top(HeaderBar().showsWindowButtons(start: false, end: false).start(cancel).end(save)), width: 680, height: 620)
        sheet = d
        cancel.onClicked { d.close() }
        save.onClicked { done(); d.close() }
        d.present(over: over ?? Windows.existing(.library))
        return d
    }
}
