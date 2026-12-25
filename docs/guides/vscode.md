# VS Code

MacSpectrum can be the other end of VS Code’s debugger: write Z80 or BASIC there, press F5, and it runs here.

## Set it up

The extension is in the source, in `Tools/vscode`. In that folder:

```
npx @vscode/vsce package
```

Then use **Install from VSIX…** in VS Code’s Extensions menu.

## Use it

Open an `.asm` or `.bas` file and press F5. Or put this in `launch.json`:

```
{
  "type": "macspectrum",
  "request": "launch",
  "name": "Run",
  "program": "${workspaceFolder}/main.asm",
  "model": "48k"
}
```

There are breakpoints on lines, with conditions and log messages; stepping, backwards as well; registers, memory and disassembly. BASIC programs have breakpoints, stepping and variables too.

To debug something another assembler built, make `program` the tape or snapshot, and `symbols` its symbol file.

`"request": "attach"` joins whatever’s running in the window.
