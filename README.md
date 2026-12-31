<div align="center">

# MacSpectrum

**Every Sinclair computer, from the ZX80 to the QL, on your Mac or on Linux.**

A native app in Swift for each (SwiftUI and Metal, or GTK 4 and libadwaita), around emulators in Rust.

<img src="docs/images/welcome.png" width="820" alt="The welcome screen: a timeline of every Sinclair computer from 1980 to 1987, and ways in to the Game Library, the debugger and the Network Studio">

</div>

Switch one on and type, load a tape, or take the whole thing apart while it runs.

- [The machines](#the-machines)
- [The Game Library](#the-game-library)
- [The debugger](#the-debugger)
- [The Network Studio](#the-network-studio)
- [The keyboard](#the-keyboard)
- [AI agents and VS Code](#ai-agents-and-vs-code)
- [Building](#building)
- [Finding your way around](#finding-your-way-around)
- [Testing](#testing)

## The machines

| | |
|:---:|:---:|
| <img src="docs/images/adder.png" alt="Adder, a snake game, on a ZX Spectrum 48K"> | <img src="docs/images/ql.png" alt="Garden, which draws plants with SuperBASIC, on a Sinclair QL"> |
| Adder, on a Spectrum 48K | Garden, in SuperBASIC on a QL |

| Family | Models |
|---|---|
| ZX80 and ZX81 | ZX80, ZX81, Timex Sinclair 1000 |
| ZX Spectrum | 16K, 48K, Spectrum+, 128, +2, +2A, +3 |
| QL | Sinclair QL, with the Minerva ROM |

Each has a window of its own, and you can have as many as you like.

**What plugged into them**

- **Controls:** Kempston, Sinclair, cursor and Fuller joysticks, and a Kempston mouse. Use a game controller, or the Mac's keyboard.
- **Storage:** Interface 1 with Microdrives, Interface 2 cartridges, and the DISCiPLE, +D and Beta disc interfaces.
- **Sound and picture:** AY sound boxes, SpecDrum, Covox and ULAplus.
- **And the rest:** the ZX Printer, on its silver paper, the Multiface, and RAM packs for the ZX81.

**What they load**

| | |
|---|---|
| Tapes | TAP, TZX, CSW, WAV, and `.p` and `.o` for the ZX81 and ZX80 |
| Discs and cartridges | DSK, TRD, SCL, MGT, MDR, and MDV for the QL |
| Snapshots | Z80, SNA, SZX |
| Programs | BASIC as text, and Z80 source, which is assembled for you |

Drop one on a window, or a ZIP of one. MacSpectrum picks a machine that suits it and starts it, and tapes load in seconds. **Rewind** takes back a lost life, and there are save states, screenshots and movies.

The picture's drawn in step with the beam, so tricks like this one work. There's only one border colour at a time:

<p align="center"><img src="docs/images/rainbow.png" width="560" alt="Rainbow: stripes of every colour in the Spectrum's border"></p>

## The Game Library

<p align="center"><img src="docs/images/library.png" width="820" alt="The Game Library's shelf of included programs: Adder, Lander, Skiing, Rainbow, Harmonograph, Round and Garden"></p>

Drag in your tapes, discs and snapshots, or a whole folder of them. Each game keeps its own machine, controls and cover, and its last five saves.

Seven programs written for MacSpectrum are included, to play with and take apart, and there's a list of classics to look out for. No commercial games are included.

## The debugger

<p align="center"><img src="docs/images/debugger.png" width="820" alt="The debugger, stopped at a breakpoint in Adder's source, with the CPU's registers and memory"></p>

It goes forwards **and backwards**, through machine code, your own source, or BASIC.

- **Breakpoints** on code, memory, ports, interrupts and BASIC lines, with conditions and log messages.
- **A profiler**, which shows where the time goes as heat beside the code, and a trace.
- **The hardware's insides**, and a graphics finder that shows memory as pictures.

BASIC has statements to step through, and variables to watch as they change:

<p align="center"><img src="docs/images/debugger-basic.png" width="820" alt="The debugger, stepping through Harmonograph's BASIC, with its variables"></p>

## The Network Studio

<p align="center"><img src="docs/images/network.png" width="820" alt="The Network Studio: a teacher's Spectrum has sent a lesson to three pupils' Spectrums, which are running it"></p>

Up to sixteen machines on one wire, all running. Here, a teacher's Spectrum has sent the class its lesson, as schools did.

## The keyboard

<p align="center"><img src="docs/images/keyboard.png" width="720" alt="A ZX Spectrum's keyboard, with every key's words and symbols"></p>

Type as you always do: letters, figures and symbols become the keys that make them, on every machine. For all those words on the keys, there's a picture of each machine's keyboard to click.

## AI agents and VS Code

An agent can type, play, load tapes, write BASIC and machine code, look at the screen, and debug. To connect Claude Code to the machine in the window, and watch it work:

```sh
claude mcp add macspectrum -- /Applications/MacSpectrum.app/Contents/MacOS/macspectrum-mcp --attach
```

*MCP ▸ Connect an AI Agent…* has this with the right path for your copy. Without `--attach`, the server has a hidden machine of its own.

There's a [VS Code extension](Tools/vscode) too: write Z80 or BASIC there, press F5, and debug it here. For scripts, there's `macspectrum-cli`, also in the app:

```sh
macspectrum-cli run game.tap --seconds 20 --screenshot game.png
```

## Building

It needs macOS 26, Xcode 26 or later, and Rust.

```sh
scripts/build-app.sh          # build/MacSpectrum.app
DEV=1 scripts/build-app.sh    # quicker to build, a little slower to run
```

If the build says `actool isn't working`, run `xcodebuild -runFirstLaunch` once. Until then the app has a plain icon, not a layered one.

### On Linux

MacSpectrum is a GNOME app on Linux, with the same core, library, debugger, Network Studio and agent tools. Releases have a `.deb` for Ubuntu and Debian (26.04's libraries or later) and a `.tar.xz` with an installer for others, for Intel and Arm. To build it you need Swift 6.2, Rust, GTK 4 and libadwaita:

```sh
scripts/linux-deps.sh           # what it builds against
scripts/install-linux.sh        # builds it, and installs it in ~/.local
```

Shortcuts use Alt where the guides have ⌘, as Ctrl is a key of the computers' own: SYMBOL SHIFT, or the QL's CTRL. The guides in the app have the right ones. [docs/linux.md](docs/linux.md) has the rest.

## Finding your way around

The guides are in the app's Help menu, and here: [getting started](docs/guides/getting-started.md), [machines](docs/guides/machines.md), [games](docs/guides/games.md), [hardware](docs/guides/hardware.md), [keyboard](docs/guides/keyboard.md), [debugging](docs/guides/debugging.md), [networking](docs/guides/networking.md), [agents](docs/guides/agents.md), [VS Code](docs/guides/vscode.md) and [shortcuts](docs/guides/shortcuts.md).

And in the source:

| | |
|---|---|
| `core` | The emulator, debugger, assembler and file formats. No clocks, threads or windows: the same input always gives the same result |
| `ffi`, `Apps/SinclairKit` | The core for C, and that for Swift |
| `cli` | `macspectrum-cli`: runs things, takes pictures, lists BASIC, looks in tapes and discs |
| `Apps/MacSpectrum` | The app; its Linux interface is in `Linux/` |
| `Apps/System` | The libraries it uses on Linux |
| `Tools/SinclairAgent`, `Tools/macspectrum-mcp` | The MCP server and debug adapter |
| `resources/programs` | The included programs |

## Testing

```sh
cargo test --release --workspace
swift test
Tests/scripts/agents.py mcp .build/debug/macspectrum-mcp    # and dap, and basic
MACSPECTRUM_SELFTEST=/tmp/test build/MacSpectrum.app/Contents/MacOS/MacSpectrum    # results.txt, and a picture of each window
scripts/screenshots.sh    # takes this page's pictures again
```

The Z80 passes ZEXALL and Patrik Rak's z80test, and with `SST_DIR` set to a copy of [SingleStepTests' Z80 tests](https://github.com/SingleStepTests/z80), all of those. The 68008 passes SingleStepTests' 68000 tests, but for those its authors list as disputed.

## Licensing

This project is publicly distributed under the GNU General Public License, version 3 or later.

James Randall, as copyright holder, retains the right to distribute and license his original code under alternative terms, including incorporation into proprietary commercial products published under the Playable Things brand.

Third-party components remain subject to their respective licences. This statement does not alter the rights granted to recipients under the GNU General Public License.

GPL 3, for everything but the ROMs. Those are their owners'.
