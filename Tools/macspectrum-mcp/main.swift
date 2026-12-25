import Foundation
import SinclairAgent
import SinclairKit

let help = """
macspectrum-mcp: MacSpectrum for AI agents (MCP) and editors (DAP), over standard input and output.

  macspectrum-mcp --attach        Drive the computer in the MacSpectrum window (the app must be open)
  macspectrum-mcp [--model ID]    Drive a computer of its own, without a window: \(Model.all.map(\.id).joined(separator: ", ")) (48k)
  macspectrum-mcp --dap           Be a debug adapter, for VS Code and other editors
  macspectrum-mcp --dap --attach  …debugging in the MacSpectrum window

The ROMs are found beside this program, or in the folder MACSPECTRUM_ROMS names.
"""

var arguments = Array(CommandLine.arguments.dropFirst())
func fail(_ s: String) -> Never { FileHandle.standardError.write(Data((s + "\n").utf8)); exit(1) }

var model = "48k"
if let i = arguments.firstIndex(of: "--model") {
    guard i + 1 < arguments.count, let m = Model.named(arguments[i + 1].lowercased()) else { fail("--model needs one of: \(Model.all.map(\.id).joined(separator: ", ")).") }
    model = m.id
    arguments.removeSubrange(i...i + 1)
}
if let odd = arguments.first(where: { !["--help", "-h", "--attach", "--dap"].contains($0) }) { fail("There’s no “\(odd)” option. Try --help.") }

if arguments.contains("--help") || arguments.contains("-h") {
    print(help)
} else if arguments.contains("--attach"), arguments.contains("--dap") {
    do { try DAPRelay.run() } catch { fail(error.localizedDescription) }
} else if arguments.contains("--attach") {
    MCPServer(tools: AppConnection(), instructions: agentInstructions).run()
} else {
    do {
        guard let roms = AgentPaths.roms else { fail("The ROMs can’t be found: say where with MACSPECTRUM_ROMS.") }
        let machine = try HeadlessMachine(roms: roms, model: model)
        if arguments.contains("--dap") {
            DAPServer(machine: machine).run()
        } else {
            let tools = SinclairTools(machine: machine)
            // Ready for typing, as if it's been on a while.
            _ = tools.call("run_until_idle", ["max": 20])
            MCPServer(tools: tools, instructions: agentInstructions).run()
        }
    } catch { fail(error.localizedDescription) }
}
