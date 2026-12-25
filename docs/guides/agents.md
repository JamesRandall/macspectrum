# AI Agents

An AI agent can use MacSpectrum as you do: type, play, load tapes and discs, write BASIC and machine code, look at the screen, and debug. It connects with MCP, the Model Context Protocol, using a small program inside the app called `macspectrum-mcp`.

## Connect one

**MCP ▸ Connect an AI Agent…** has the commands for this copy of the app, ready to copy. For Claude Code, it’s this:

```
claude mcp add macspectrum -- /Applications/MacSpectrum.app/Contents/MacOS/macspectrum-mcp --attach
```

Then open MacSpectrum, start the agent, and ask it for something: “write a snake game in BASIC and play it”, or “find where this game keeps the lives”.

## Attached, or on its own

With `--attach`, it works the machine in front in the app, as you watch. A light in the machine’s toolbar shows when an agent’s connected. Without it, it runs a computer of its own, with no window; `--model zx81` says which.

With several machines on a network, it can ask for any of them.

## What it’s doing

**MCP ▸ Activity Log** lists everything agents have done. To stop them connecting at all, turn off **Let agents attach** in Settings. Only programs running as you, on this Mac, can.
