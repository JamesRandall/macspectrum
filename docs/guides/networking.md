# Network Studio

Up to 64 Spectrums could share a wire through their Interface 1s, and QLs had the same socket. **Window ▸ Network Studio** has up to sixteen of them on one, all running.

## Start with a template

- **Two Spectrums, One Message**: one sends, the other listens.
- **A Classroom**: the teacher sends a program to three pupils, whose Spectrums load it and run it.
- **An Empty Network**: two Spectrums, and it’s up to you.

Click a machine to choose it: it’s then the one you type at and hear, and the one the debugger and the other windows are about. Double-click it for a window of its own. Drag them about as you like. Below, the strip shows who’s been on the wire.

## In BASIC

On the Spectrum, each machine needs a number:

```
FORMAT "n";1
```

Then, to send a line to station 2:

```
10 OPEN #4;"n";2
20 PRINT #4;"Hello"
30 CLOSE #4
```

And on station 2, to hear it from station 1:

```
10 OPEN #4;"n";1
20 INPUT #4;a$
30 CLOSE #4
40 PRINT a$
```

Whole programs go with `SAVE *"n";2` and `LOAD *"n";1`. Station 0 is everyone: what’s sent there goes to every machine that’s listening to station 0. Nobody acknowledges a broadcast, so they have to be listening first.

A program that starts itself after `LOAD *"n"` should `PRINT` something before it uses PAPER, INK or the like. Until it does, they go to the network, not the screen.

On the QL, `NET 1` sets the number, and `neto_2` and `neti_1` are the ways out and in.

## Keep it

**Save** keeps the network in a file, with every machine as it is. When you close the studio, the last one’s kept, and offered when you come back.
