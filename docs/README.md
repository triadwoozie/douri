# Dōri user guide

Dōri is a music studio for recording performances, arranging samples and MIDI, writing sung parts with Aria, and mixing a song down to audio. Work through the first session if you're new to Dōri, or jump straight to the task at hand.

## Start a song

[Getting started and your first session](getting-started.md) covers installation, the Start Screen, and the workspace. You'll save a project and play a loop.

## Find a workflow

| I want to… | Guide |
| --- | --- |
| Record a take, arrange a song, or fix its timing | [Recording and arrangement](recording-and-arrangement.md) |
| Write notes, program drums, or load an instrument | [Piano Roll, Step Sequencer, and instruments](midi-and-instruments.md) |
| Write lyrics, shape a sung phrase, or add a harmony | [Creating vocals with Aria](aria-vocals.md) |
| Balance tracks, route sends, or use the built-in effects | [Mixing, routing, and effects](mixing-and-effects.md) |
| Load a third-party instrument or effect | [Using plugins](plugins.md) |
| Find samples or recover a project | [File Browser, projects, and audio export](file-browser-and-export.md) |
| Deliver a mix or individual tracks | [Bounce a mix to WAV](file-browser-and-export.md#bounce-a-mix-to-wav) or [export tracks and stems](file-browser-and-export.md#export-tracks-and-stems) |

## User reference

[Keyboard shortcuts and supported formats](shortcuts-and-formats.md) lists the default Windows and Linux keys and where to open, import, or export compatible files.

## Accessibility

Dōri sends accessible names and roles through AccessKit to screen readers on Linux (AT-SPI) and Windows (UI Automation). Transport buttons report their names and on/off state; mixer faders, pan knobs, send levels, hardware knobs, and the master volume expose slider values with increment and decrement actions. Keep the default `accessibility` Cargo feature enabled when building from source.

## System requirements

Get a 64-bit x86 (`x86_64` or `win64`) package from the [latest Dōri release](https://github.com/triadwoozie/douri/releases/latest).

| System | What you need |
| --- | --- |
| Linux | A 64-bit x86 PC, a graphical desktop, a current graphics driver, and a working system audio output. Use the AppImage installer, the portable archive, or the RPM if your distribution uses it. |
| Windows | A 64-bit x86 PC running Windows 10 or 11, a current graphics driver, and a working audio output. Use the setup program or the portable ZIP. |

You can start with headphones and samples you already have. Connect a microphone or audio interface to record audio, or a MIDI controller to play an instrument. Leave room on a writable drive for recordings, sample libraries, and exports. Dōri is still in alpha; keep a separate copy of important projects and their source recordings.
