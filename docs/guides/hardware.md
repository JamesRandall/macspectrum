# Hardware

**Machine ▸ Hardware…** shows what can be plugged in to the machine in front. It’s only ever what that machine could have had. Some things need it switched off and on again, which is done for you.

## Joysticks

Kempston, Sinclair (both ports) and cursor joysticks. A game asks which you have, and Kempston is the usual answer. A controller is the first joystick, and a second controller is the second.

There’s no controller? **Machine ▸ Joystick on the Keyboard** (⌘J) makes the arrow keys and the space bar one.

## Kempston mouse

Plug it in here, then choose in **Settings ▸ Keyboard** how your Mac’s mouse works it. *Captured* takes it when you click the screen, and Control and Option together let it go.

## Interface 1 and Microdrives

Interface 1 adds Microdrives, a serial port and the network. With it fitted, put a cartridge in with **File ▸ Put Something in Drive 1…**, or make a blank one, which is already formatted.

```
SAVE *"m";1;"myprog" LINE 10
CAT 1
LOAD *"m";1;"myprog"
```

A QL has its Microdrives built in. `DIR mdv1_` lists one, and one with a program called BOOT starts it when the QL’s switched on.

## Discs

The +3 has its own drive, and can have a second. A 48K or a 128 can have a disc interface instead, listed in the Hardware window. What’s saved goes into the disc’s own file. A copy of how it was before MacSpectrum first changed it is kept: see **Settings ▸ General**.

## Printers

The ZX Printer burns dots off silver paper. LPRINT, LLIST and COPY work it, and **Machine ▸ Print Centre** has the paper, which saves as a PDF.

## Sound

The 128’s sound chip can be added to a 48K, and there are add-ons that play samples, for the programs that know about them.

## ROMs of your own

A row marked as a ROM takes a file: a cartridge, or a ROM to use in place of the usual one. MacSpectrum keeps a copy.
