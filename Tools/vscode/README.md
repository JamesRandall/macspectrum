# MacSpectrum: Sinclair debugger

Debug Z80 and BASIC programs from VS Code, running in [MacSpectrum](../../README.md)'s window: on a ZX80, ZX81, any ZX Spectrum, or a QL.

Open an `.asm` or `.bas` file and press F5: MacSpectrum assembles it, with its includes, or types it in, and starts it. Or with a configuration like this in `launch.json`:

```json
{ "type": "macspectrum", "request": "launch", "name": "Run", "program": "${workspaceFolder}/main.asm", "model": "128k" }
```

`model` is `zx80`, `zx81`, `ts1000`, `16k`, `48k`, `plus`, `128k`, `plus2`, `plus2a`, `plus3` or `ql`; without it, the program goes on whichever is on, or needed. `options` fits add-ons to it.

**Assembler.** To debug something built by another assembler, make `program` the tape, disc or snapshot and `symbols` its symbol file (sjasmplus, Pasmo, RASM, WinAPE or VICE). There are breakpoints on lines, labels, instructions and data, with conditions, counts and log messages; stepping back and running backwards, over the last minute; registers (which you can change), memory and disassembly.

**BASIC.** Breakpoints go on lines with numbers, and their conditions and log messages are in BASIC (`score > 10 AND n$ = "FRED"`). Stepping goes a statement at a time, over, into and out of subroutines and procedures. *BASIC errors*, among the breakpoints, stops the program where it goes wrong. Hovers, watches and the Debug Console work out expressions with the program's variables.

**The QL.** SuperBASIC is debugged as above. Machine code is by disassembly: *Open Disassembly View*, as there's no 68008 assembler here.

`"request": "attach"` joins whatever's running in the window. What the program prints (`LPRINT`) is in the Debug Console.

To install it from here: `npx @vscode/vsce package` in this folder, then *Install from VSIX…* in VS Code.
