import Foundation
import Observation
import SinclairAgent
import SinclairKit

/// What agents have done here.
@MainActor @Observable
final class AgentLog {
    static let shared = AgentLog()
    enum ServerState: Equatable { case notStarted, serving, inUse, failed(String) }
    struct Entry: Identifiable {
        enum Kind { case call(tool: String, arguments: String, result: String, images: [Data], isError: Bool, took: Duration), connected, disconnected }
        let id = UUID()
        let time = Date()
        let kind: Kind
        init(kind: Kind) { self.kind = kind }
    }
    private(set) var entries: [Entry] = []
    var serverState = ServerState.notStarted
    private(set) var connections = 0
    private(set) var callsRunning = 0

    func clear() { entries.removeAll() }
    private func add(_ k: Entry.Kind) {
        entries.append(Entry(kind: k))
        if entries.count > 1000 { entries.removeFirst(100) }
    }
    func connected(_ on: Bool) { connections += on ? 1 : -1; add(on ? .connected : .disconnected) }
    func began() { callsRunning += 1 }
    func ended(_ k: Entry.Kind) { callsRunning -= 1; add(k) }
}

/// The tools agents have, on the machines in the app's windows, with what's done logged.
final class AppAgent: ToolProvider, @unchecked Sendable {
    @MainActor static let shared = AppAgent()
    private let machine = MachineAgent(nil)
    private lazy var tools = SinclairTools(machine: machine)
    private var server: AgentSocketServer?

    @MainActor func start() {
        guard server == nil, AppSettings.shared.servesAgents,
              !AppSettings.isSelfTest || ProcessInfo.processInfo.environment["MACSPECTRUM_AGENT_SOCKET"] != nil else { return }
        let s = AgentSocketServer(tools: self, machine: machine)
        s.onDebugger = { on in Task { @MainActor in Machine.debuggers += on ? 1 : -1 } }
        s.onConnection = { on in Task { @MainActor in AgentLog.shared.connected(on) } }
        do {
            try s.start()
            server = s
            AgentLog.shared.serverState = .serving
        } catch AgentSocketServer.StartError.inUse {
            AgentLog.shared.serverState = .inUse
        } catch { AgentLog.shared.serverState = .failed(error.localizedDescription) }
    }

    // MARK: ToolProvider: the tools, logged

    var toolList: [[String: Any]] { tools.toolList }
    func call(_ name: String, _ a: [String: Any]) -> [String: Any] {
        DispatchQueue.main.sync { MainActor.assumeIsolated { AgentLog.shared.began() } }
        let clock = ContinuousClock(), from = clock.now
        let r = tools.call(name, a)
        let took = clock.now - from
        let parts = r["content"] as? [[String: Any]] ?? []
        let arguments = a.isEmpty ? "" : (try? JSONSerialization.data(withJSONObject: a, options: [.sortedKeys, .withoutEscapingSlashes])).map { String(decoding: $0, as: UTF8.self) } ?? ""
        let entry = AgentLog.Entry.Kind.call(tool: name, arguments: arguments, result: parts.compactMap { $0["text"] as? String }.joined(separator: "\n"),
                                             images: parts.compactMap { ($0["data"] as? String).flatMap { Data(base64Encoded: $0) } },
                                             isError: r["isError"] as? Bool ?? false, took: took)
        Task { @MainActor in
            AgentLog.shared.ended(entry)
            Fleet.shared.front.sync()
        }
        return r
    }
}

/// A machine, as agents' tools drive it: one of them, or whichever's in front.
final class MachineAgent: AgentMachine, AgentRecorder, @unchecked Sendable {
    private let id: UUID?
    @MainActor private static var others: [UUID: MachineAgent] = [:]
    init(_ id: UUID?) { self.id = id }

    private func main<T>(_ f: @MainActor () throws -> T) rethrows -> T {
        if Thread.isMainThread { return try MainActor.assumeIsolated(f) }
        return try DispatchQueue.main.sync { try MainActor.assumeIsolated(f) }
    }
    /// The one it's for, switched on.
    @MainActor private func machine() throws -> Machine {
        guard let id else {
            let m = Fleet.shared.current
            guard m.isOn else { throw SinclairError("The computer couldn’t be switched on.") }
            return m
        }
        guard let m = Fleet.shared.machine(id), m.isOn else { throw SinclairError("That computer’s been switched off.") }
        return m
    }
    private func host() throws -> EmulatorHost { try main { try machine().host! } }

    /// Every machine that's on, the one in front first.
    var machines: [AgentComputer] {
        main {
            let f = Fleet.shared, on = f.machines.filter(\.isOn)
            Self.others = Self.others.filter { k, _ in on.contains { $0.id == k } }
            if on.isEmpty { return [AgentComputer(id: "1", name: "Whichever’s switched on", machine: self)] }
            return (on.filter { $0 === f.front } + on.filter { $0 !== f.front }).map { m in
                let a = Self.others[m.id] ?? MachineAgent(m.id)
                Self.others[m.id] = a
                return AgentComputer(id: "\(m.number)", name: m.station ?? "\(m.model.name) \(m.number)", machine: a)
            }
        }
    }
    func setModel(_ id: String) throws {
        try main {
            let m = try machine()
            m.change(to: id)
            if let e = m.error { m.error = nil; throw SinclairError(e) }
        }
    }

    func use<T>(_ body: @escaping (Sinclair) throws -> T) throws -> T { try host().ask(body) }
    func command(_ name: String, _ a: [String: Any]) throws -> Any {
        let (r, gone) = try host().command(name, a)
        if !gone.isEmpty { try main { try machine().forget(gone) } }
        return r
    }
    func advance(seconds: Double, input: Keys?) throws -> [String: Any]? { try host().advance(seconds: seconds, input: input) }
    func setRunning(_ running: Bool) throws {
        try host().isPaused = !running
        Task { @MainActor in try? self.machine().sync() }
    }
    func interrupt() { DispatchQueue.main.async { MainActor.assumeIsolated { try? self.machine().host?.interrupt() } } }
    func runOn(while going: () -> Bool) throws -> [String: Any]? {
        try setRunning(true)
        while going() {
            let (paused, why) = try host().stop
            if paused { return why }
            Thread.sleep(forTimeInterval: 0.01)
        }
        try setRunning(false)
        return nil
    }
    var isRunning: Bool { (try? !host().isPaused) ?? false }
    func open(_ path: String, _ a: [String: Any]) throws -> Any {
        try main { try machine().start(URL(fileURLWithPath: path), run: a["start"] as? Bool ?? true, drive: EmulatorHost.drive(a["drive"]), more: a) }
    }

    // MARK: AgentRecorder

    func startRecording(to file: URL) throws { try main { try machine().startRecording(file) } }
    func stopRecording() throws -> URL? {
        guard let r = try main({ try machine().takeRecorder() }) else { return nil }
        let done = DispatchSemaphore(value: 0)
        var failed: Error?
        Task.detached { do { try await r.finish() } catch { failed = error }; done.signal() }
        done.wait()
        if let failed { throw failed }
        return r.url
    }
}
