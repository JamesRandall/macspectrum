import SinclairKit
import SwiftUI

/// Several machines on one wire, on a canvas, all of them running.
struct NetworkStudioView: View {
    @State private var session = NetworkSession.shared

    var body: some View {
        Group {
            if session.isOpen {
                HSplitView {
                    VStack(spacing: 0) {
                        NetworkCanvas(session: session)
                        Divider()
                        TrafficStrip(session: session).frame(height: 24 + 12 * Double(session.stations.count))
                    }.frame(minWidth: 520, maxWidth: .infinity, maxHeight: .infinity)
                    if let m = session.station(session.selected) { StationPanel(session: session, machine: m).id(m.id).frame(minWidth: 340, idealWidth: 400, maxWidth: 560) }
                }
            } else { start }
        }
        .frame(minWidth: 900, minHeight: 560)
        .navigationTitle("Network Studio")
        .navigationSubtitle(session.isOpen ? "\(session.name) · \(session.stations.count) machines" : "")
        .toolbar {
            ToolbarItemGroup {
                if session.isOpen {
                    HStack(spacing: 6) {
                        Circle().fill(session.isBusy ? Color.green : .secondary.opacity(0.3)).frame(width: 9, height: 9).shadow(color: session.isBusy ? .green : .clear, radius: 4)
                        Text("Wire").font(.caption)
                    }.padding(.horizontal, 6).accessibilityElement().accessibilityLabel(session.isBusy ? "The wire’s busy" : "The wire’s quiet")
                    Button { session.togglePause() } label: { Label(session.paused ? "Resume" : "Pause", systemImage: session.paused ? "play.fill" : "pause.fill") }.help(session.paused ? "Carry on" : "Pause every machine")
                }
                Menu {
                    ForEach(["48k", "plus", "128k", "plus2", "ql"].compactMap(Model.named)) { m in Button(m.name) { session.add(m.id) } }
                } label: { Label("Add a Machine", systemImage: "plus") }.help("Put another machine on the wire")
                if session.isOpen {
                    Button { session.save() } label: { Label("Save", systemImage: "square.and.arrow.down") }.help("Save the network, with every machine as it is")
                    Button { session.putAway() } label: { Label("Close Network", systemImage: "xmark.circle") }.help("Switch it all off. It’s kept, to carry on with")
                }
            }
        }
        .alert("Network Studio", isPresented: Binding(get: { session.error != nil }, set: { if !$0 { session.error = nil } })) { Button("OK") {} } message: { Text(session.error ?? "") }
        .onDisappear { if !AppSettings.isSelfTest { session.putAway() } }
    }

    private var start: some View {
        VStack(spacing: 26) {
            VStack(spacing: 8) {
                Text("Network Studio").font(.largeTitle.bold())
                Text("ZX Net joined up to 64 Spectrums with a cable through their Interface 1s. The QL has the same socket.").foregroundStyle(.secondary)
            }
            HStack(alignment: .top, spacing: 16) {
                ForEach(NetworkTemplate.all) { t in
                    Button { session.begin(t) } label: {
                        VStack(alignment: .leading, spacing: 10) {
                            Image(systemName: t.symbol).font(.title).foregroundStyle(.cyan)
                            Text(t.name).font(.headline)
                            Text(t.about).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                            Spacer(minLength: 0)
                        }
                        .padding(18).frame(width: 240, height: 190, alignment: .topLeading)
                        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12)).contentShape(RoundedRectangle(cornerRadius: 12))
                    }.buttonStyle(.plain)
                }
            }
            HStack {
                Button("Open a Network…") { session.openFile() }
                if FileManager.default.fileExists(atPath: NetworkSession.last.path) { Button("Carry On With the Last One") { session.open(NetworkSession.last) } }
            }
        }.frame(maxWidth: .infinity, maxHeight: .infinity).padding(30)
    }
}

private struct NetworkCanvas: View {
    let session: NetworkSession
    private let size = CGSize(width: 212, height: 190)

    var body: some View {
        GeometryReader { g in
            let bus = g.size.height * 0.94
            ZStack {
                Canvas { c, s in
                    var x = 12.0
                    while x < s.width { var y = 12.0; while y < s.height { c.fill(Path(ellipseIn: CGRect(x: x, y: y, width: 1.5, height: 1.5)), with: .color(.primary.opacity(0.1))); y += 24 }; x += 24 }
                    // The wire, and a lead from it to each. (Lit, when it's in use.)
                    let bits = session.traffic.last ?? 0
                    let xs = session.stations.map { place($0, s).x }
                    if let a = xs.min(), let b = xs.max() {
                        c.stroke(Path { $0.move(to: CGPoint(x: a, y: bus)); $0.addLine(to: CGPoint(x: b, y: bus)) }, with: .color(bits != 0 ? .cyan : .secondary.opacity(0.6)), style: StrokeStyle(lineWidth: 4, lineCap: .round))
                    }
                    for (i, m) in session.stations.enumerated() {
                        let p = place(m, s), on = bits >> i & 1 != 0
                        c.stroke(Path { $0.move(to: CGPoint(x: p.x, y: p.y + size.height / 2)); $0.addLine(to: CGPoint(x: p.x, y: bus)) }, with: .color(on ? .cyan : .secondary.opacity(0.6)), lineWidth: 2.5)
                        c.fill(Path(ellipseIn: CGRect(x: p.x - 5, y: bus - 5, width: 10, height: 10)), with: .color(on ? .cyan : .secondary))
                    }
                }
                ForEach(session.stations) { m in
                    StationCard(machine: m, selected: session.selected == m.id)
                        .frame(width: size.width, height: size.height)
                        .position(place(m, g.size))
                        .onTapGesture { session.selected = m.id }
                        .simultaneousGesture(TapGesture(count: 2).onEnded { session.selected = m.id; Windows.openMachine(m) })
                        .gesture(DragGesture(minimumDistance: 4).onChanged { d in
                            session.selected = m.id
                            session.places[m.id] = CGPoint(x: min(0.98, max(0.02, d.location.x / g.size.width)), y: min(0.85, max(0.05, d.location.y / g.size.height)))
                        })
                        .contextMenu { StationItems(session: session, machine: m) }
                }
            }
        }
        .background(Color(nsColor: .underPageBackgroundColor))
        .clipped()
    }
    private func place(_ m: Machine, _ s: CGSize) -> CGPoint {
        let p = session.places[m.id] ?? .zero
        return CGPoint(x: min(s.width - size.width / 2 - 8, max(size.width / 2 + 8, p.x * s.width)), y: min(s.height * 0.94 - size.height / 2 - 14, max(size.height / 2 + 8, p.y * s.height)))
    }
}

private struct StationItems: View {
    let session: NetworkSession, machine: Machine
    var body: some View {
        Button("Open in a Window") { Windows.openMachine(machine) }
        Button("Debugger") { session.selected = machine.id; Windows.open(.debugger) }
        Button("Hardware…") { session.selected = machine.id; Windows.open(.hardware) }
        Divider()
        Button("Reset") { machine.reset() }
        Button("Take Off the Network", role: .destructive) { session.remove(machine) }
    }
}

private struct StationCard: View {
    let machine: Machine, selected: Bool
    var body: some View {
        VStack(spacing: 6) {
            TimelineView(.animation(minimumInterval: 1 / 25)) { _ in
                if let i = machine.host?.published.picture.image { Image(decorative: i, scale: 1).resizable().interpolation(.medium) } else { Color.black }
            }.clipShape(RoundedRectangle(cornerRadius: 5))
            HStack(spacing: 6) {
                Circle().fill(machine.lights.contains(.network) ? Color.cyan : .secondary.opacity(0.3)).frame(width: 7, height: 7)
                Text(machine.station ?? "").font(.callout.weight(.semibold)).lineLimit(1)
                Spacer(minLength: 0)
                if machine.stopReason != nil { Image(systemName: "ladybug.fill").foregroundStyle(.red) }
                Text(WelcomeScreen.short(machine.model)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(8)
        .background(Color(nsColor: .windowBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(selected ? Color.accentColor : .secondary.opacity(0.35), lineWidth: selected ? 2.5 : 1) }
        .shadow(color: .black.opacity(0.18), radius: 5, y: 2)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(machine.station ?? ""), a \(machine.model.name)")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }
}

/// The machine that's chosen, to use.
private struct StationPanel: View {
    let session: NetworkSession
    @Bindable var machine: Machine
    @State private var name = ""
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ZStack {
                Color.black
                ScreenView(machine: machine).accessibilityLabel("The \(machine.station ?? "") machine’s screen")
                MachineBadges(machine: machine)
            }.aspectRatio(4 / 3, contentMode: .fit).clipShape(RoundedRectangle(cornerRadius: 8))
            Text("Click the screen, and type. You hear this one.").font(.caption).foregroundStyle(.secondary)
            HStack {
                TextField("Name", text: $name).onSubmit { session.rename(machine, name) }
                Text(machine.model.name).foregroundStyle(.secondary).fixedSize()
            }
            HStack {
                Button("Open in a Window") { Windows.openMachine(machine) }
                Button("Debugger") { Windows.open(.debugger) }
                Menu("More") { StationItems(session: session, machine: machine) }.fixedSize()
            }
            Divider()
            Text(machine.model.family == .ql ? "NET 1 makes this station 1. LBYTES neti_2,address reads from station 2, and OPEN #4,neto_2 writes to it." : "FORMAT \"n\";1 makes this station 1. OPEN #4;\"n\";2 is a channel to station 2: PRINT #4 sends, once it’s closed or its buffer’s full, and INPUT #4 waits to hear.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
            Spacer(minLength: 0)
        }
        .padding(14)
        .onAppear { name = machine.station ?? "" }
        .alert("MacSpectrum", isPresented: Binding(get: { machine.error != nil }, set: { if !$0 { machine.error = nil } })) { Button("OK") {} } message: { Text(machine.error ?? "") }
    }
}

/// Who's been on the wire, for the last half a minute.
private struct TrafficStrip: View {
    let session: NetworkSession
    var body: some View {
        Canvas { c, s in
            let left = 110.0, w = (s.width - left - 12) / 300
            for (i, m) in session.stations.enumerated() {
                let y = 12 + Double(i) * 12
                c.draw(Text(m.station ?? "").font(.system(size: 9)).foregroundStyle(.secondary), at: CGPoint(x: 10, y: y + 4), anchor: .leading)
                c.fill(Path(CGRect(x: left, y: y, width: 300 * w, height: 8)), with: .color(.primary.opacity(0.05)))
                for (n, bits) in session.traffic.enumerated() where bits >> i & 1 != 0 {
                    c.fill(Path(CGRect(x: left + Double(300 - session.traffic.count + n) * w, y: y, width: w + 0.4, height: 8)), with: .color(.cyan))
                }
            }
        }
        .accessibilityElement().accessibilityLabel("Traffic on the wire over the last thirty seconds")
    }
}
