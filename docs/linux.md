# MacSpectrum on Linux

MacSpectrum builds on Linux from the same package as on the Mac: the same core,
the same app logic, and a GNOME user interface (GTK 4 and libadwaita) in
place of SwiftUI and AppKit. It's developed on Ubuntu 26.04 (GTK 4.22,
libadwaita 1.9, SDL 3.4, GStreamer 1.28, Swift 6.4).

```sh
scripts/linux-deps.sh                        # the packages to build against (Ubuntu and Debian)
PROFILE=quick scripts/build-core.sh          # the core
swift build && .build/debug/MacSpectrum
scripts/install-linux.sh                     # builds it optimised and installs it in ~/.local (--uninstall)
```

The installed app lives in `PREFIX/lib/macspectrum`, with `macspectrum-mcp`,
`macspectrum-cli`, its ROMs, programs, guides and licences, linked from `PREFIX/bin`. Its
desktop entry, icon, file types and AppStream details are in
`PREFIX/share`. Swift's own libraries are linked in, so it runs without
Swift; GTK, libadwaita, SDL and GStreamer are the system's. Its files are in
`~/.local/share/MacSpectrum`, where the Mac has `~/Library/Application
Support/MacSpectrum`; states and saves are the same on both.

## Releases

When a release is published on GitHub, `.github/workflows/release-linux.yml`
runs `scripts/package-linux.sh VERSION` on Ubuntu 26.04, for Intel and Arm,
and attaches what it makes beside the Mac's disk image:

| File | For |
|---|---|
| `macspectrum_VERSION_amd64.deb`, `_arm64.deb` | Ubuntu and Debian: apt installs what it depends on |
| `MacSpectrum-VERSION-linux-x86_64.tar.xz`, `-aarch64` | Other distributions: unpacked, `./install.sh` |

Run by hand (Actions ▸ Linux release ▸ Run workflow, with the tag), it makes
them again and replaces those attached. The script also runs here, into
`.build/releases/VERSION/linux`.

## How the code divides

| | |
|---|---|
| `core/`, `ffi/`, `cli/`, `Tools/` | Both |
| `Apps/SinclairKit` | Both; `Linux/` has a `CGImage` of its own, a PNG encoder, LZ4 in Apple's container, and printing with Cairo |
| `Apps/MacSpectrum/Services`, `Library`, `Network/NetworkSession.swift`, `Debugger/DebuggerModel.swift` | The app's logic: both |
| `Apps/MacSpectrum/UI`, `Audio`, `Rendering`, and the views in `Debugger`, `Library` and `Network` | The Mac's interface |
| `Tools/quicklook` | The Mac's Quick Look extension. (What it shows is built and tested on both.) |
| `Apps/MacSpectrum/Linux` | The Linux interface |
| `Apps/System` | GTK, SDL, GStreamer, Cairo and zlib, through pkg-config |

`Package.swift` picks between them by the platform it's built on. The shared
code asks for what only the platform can do through `Platform`: files to
open and save, the clipboard, pictures, the Trash. Where a type's named by
the shared code but each has its own, it goes by the same name on both:
`Renderer`, `AudioOutput`, `VideoRecorder`, `InputCenter`, `Updates`.

In `Apps/MacSpectrum/Linux`:

- `App.swift`: the application, its windows, and every command and shortcut (`Commands`), which the menus are made from.
- `GTK/`: a thin Swift layer over GTK and libadwaita. GTK owns the widgets, and a wrapper just points at one. `track { … }` runs a closure again whenever the `@Observable` state it reads changes, for as long as the widget lives.
- `Services/`: the picture (the Mac's Metal shader, in GLSL), sound and controllers (SDL), recordings (GStreamer), keys, printing, and stand-ins for the few parts of Foundation that Linux hasn't got.
- `UI/`, `Debugger/`: the windows.

## What's different from the Mac

- **Shortcuts** use Alt where the Mac uses ⌘, as Ctrl is a key of the computers' own: Alt+O, Alt+P, and so on. ⇧⌘ is Alt+Shift, and ⌥⌘ is Ctrl+Alt, but for the Tape Deck (Alt+Shift+T) and the Debugger (Alt+Shift+D), as Ctrl+Alt+T and Ctrl+Alt+D are the desktop's. Running the BASIC in the editor is Ctrl+Return. They're all in menu ▸ Keyboard Shortcuts, and the guides in the app have them (`GuideWindow.here`; the files in `docs/guides` are the Mac's).
- **Keys.** SYMBOL SHIFT is Ctrl, or right Alt (AltGr); on a QL those are CTRL and ALT. Left Alt is only for shortcuts. F6 to F9 are the debugger's, as on the Mac. F11 is full screen.
- **The mouse.** Following it is as on the Mac. Captured, its pointer's hidden and what it does goes to the Kempston mouse, but Wayland doesn't let GTK hold it still: it stops at the edges of the window. Ctrl and Alt together let it go.
- **The toolbar** can't be changed. It has what the Mac's starts with, less of it when the window's narrow, and the menu has everything.
- **Quick saves** in the menu are times, without their pictures. Those are in a game's Details.
- **Printing** is with GTK's print dialog, and the paper's drawn with Cairo.
- **The Network Studio's** machines are on one drawing: the arrows go from one to another, and Return opens it.
- **Files and folders** are asked for separately by the library, as GTK has a dialog for each. Copying several files off a disc asks where for one after another.
- **Quick Look.** Files has nothing like the Mac's extension, so there's none: tapes and discs show what's in them once they're open.
- **Updates.** There's no Sparkle, and nothing installs itself. Once a day the app asks GitHub for the latest release, and shows a notification if it's newer, which opens its page; Settings ▸ General turns that off. Check for Updates asks there and then.
- `Services/Screenshots.swift`, which takes the documentation's pictures, is only for the Mac.

## Testing it where no one sees

`scripts/linux-headless.sh` runs a private GNOME Shell with no screen:

```sh
scripts/linux-headless.sh macspectrum-test &
eval "$(scripts/linux-headless.sh --env macspectrum-test)"
SDL_AUDIODRIVER=dummy MACSPECTRUM_SELFTEST=/tmp/out .build/debug/MacSpectrum
```

The app goes through its own windows, with settings and files apart from
yours, and leaves a picture of each and `results.txt` in the folder.
