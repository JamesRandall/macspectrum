# Debugging

**Debug ▸ Debugger** (⌥⌘D) opens the debugger on the machine in front. It has two sides: machine code, and BASIC.

## Machine code

Click beside a line for a breakpoint. Right-click for a condition or a message to log instead of stopping. The **Breakpoints** tab adds others: on reading or writing memory, on a port, and on interrupts.

Conditions are expressions with registers, memory and symbols in them: `a == 3 && hl > $8000`, `[$5C08] != 0`.

- **Into** goes one instruction, **Over** goes past a CALL, **Out** runs to the return.
- **Back** undoes the last instruction, and **Reverse** runs backwards to the breakpoint before. They work over the time Rewind keeps.
- **Memory** shows changes since the last stop. **Jump** goes to each part, paged in or not.
- **Profile** counts where the time goes, and shows it as heat beside the code.
- **Hardware** shows what every chip’s doing.

Open an `.asm` file and it’s assembled, with its own labels and lines in the debugger.

## BASIC

**Debug ▸ BASIC Program** (⌘B) shows the program as text. Change it and press **Run**. Click beside a line number for a breakpoint, and step a statement at a time. Variables show their values as they change, and the program can stop where an error happens, before you lose sight of it.

## Graphics finder

**Debug ▸ Graphics Finder** (⌥⌘G) shows memory as pictures. Slide through it until the sprites appear. It’s where they are; what you do about it is up to you.
