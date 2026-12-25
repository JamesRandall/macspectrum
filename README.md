# MacSpectrum

Every Sinclair computer for your Mac: a native app in Swift, around emulators in Rust.

- **The machines.** ZX80, ZX81 and Timex Sinclair 1000; ZX Spectrum 16K, 48K, Spectrum+, 128, +2, +2A and +3; and the QL. Each has a window of its own, as many as you like.
- **What plugged into them.** Kempston, Sinclair, cursor and Fuller joysticks, a Kempston mouse, Interface 1 with Microdrives and the network, Interface 2 cartridges, DISCiPLE, +D and Beta disc interfaces, Multiface, ZX Printer, AY sound boxes, SpecDrum, Covox and ULAplus.
- **Tapes, discs and the rest.** TAP, TZX, CSW, WAV, SNA, Z80, SZX, DSK, MGT, TRD, SCL, MDR, `.p`, `.o`, QL `.mdv`, BASIC as text, and Z80 source, or a ZIP of one. They start themselves, and tapes load in seconds.
- **The Game Library.** Your own games, a few programs written for MacSpectrum, and a list of classics to look out. No commercial games are included.
- **Rewind**, save states, screenshots and movies.
- **The debugger.** Goes forwards and backwards, through machine code, your source or BASIC. Breakpoints on code, memory, ports, interrupts and BASIC lines, with conditions and log messages; a profiler and a trace; the hardware's insides; a graphics finder.
- **The Network Studio.** Several machines on one wire.
- **Agents and editors.** An MCP server and a debug adapter, for the machine in the window or a hidden one.

## Building

It needs macOS 26, Xcode 26 or later and Rust.

```sh
scripts/build-app.sh          # build/MacSpectrum.app
DEV=1 scripts/build-app.sh    # quicker to build, a little slower to run
```

If the build says `actool isn't working`, run `xcodebuild -runFirstLaunch` once. Until then the app has a plain icon, not a layered one.

## Keys

Type as you always do: letters, figures and symbols become the keys that make them, on every machine. *Help ▸ Keyboard* explains the rest, and has a picture of each keyboard.

## Agents, and VS Code

```sh
claude mcp add macspectrum -- /Applications/MacSpectrum.app/Contents/MacOS/macspectrum-mcp --attach
```

*MCP ▸ Connect an AI Agent…* has this with the right path. Without `--attach`, the server has a hidden machine of its own. The VS Code extension is in [Tools/vscode](Tools/vscode).

## What's where

| | |
|---|---|
| `core` | The emulator, debugger, assembler and file formats. No clocks, threads or windows: the same input always gives the same result |
| `ffi`, `Apps/SinclairKit` | The core for C, and that for Swift |
| `cli` | `macspectrum-cli`, for scripts: runs things, takes pictures, lists BASIC, looks in tapes and discs |
| `Apps/MacSpectrum` | The app |
| `Tools/SinclairAgent`, `Tools/macspectrum-mcp` | The MCP server and debug adapter |
| `resources/programs` | The included programs |

## Testing

```sh
cargo test --release --workspace
swift test
Tests/scripts/agents.py mcp .build/debug/macspectrum-mcp    # and dap, and basic
MACSPECTRUM_SELFTEST=/tmp/test build/MacSpectrum.app/Contents/MacOS/MacSpectrum    # results.txt, and a picture of each window
```

The Z80 passes ZEXALL and Patrik Rak's z80test, and with `SST_DIR` set to a copy of [SingleStepTests' Z80 tests](https://github.com/SingleStepTests/z80), all of those. The 68008 passes SingleStepTests' 68000 tests, but for those its authors list as disputed.

## Licence

GPL 3, for everything but the ROMs. Those are their owners'.
