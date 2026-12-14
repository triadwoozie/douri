# Getting started and your first session

[User guide home](README.md)

Make a small session with one repeating audio loop. Have a WAV loop handy, preferably one with a known tempo, and connect the speakers or headphones you want to use.

## Launch Dōri

Download the package for your computer from the [latest release](https://github.com/triadwoozie/douri/releases/latest).

- **Windows:** Run `Dori-Setup-…-x86_64.exe` and open Dōri from the Start menu. For the portable download, extract the ZIP to a folder and open `douri.exe` from that folder. If Windows warns about an unsigned download, verify that it came from the release page before choosing whether to run it.
- **Linux:** For the AppImage installer, allow the downloaded file to run as a program in its file properties, then open it and follow the installer. Open Dōri from your applications menu after installing the AppImage or RPM package. For the portable download, extract the archive and open `douri` inside the extracted folder.

## Create or open a project

![Start Screen with Empty Project selected and Details expanded](screenshots/start-screen.webp)

1. On the Start Screen, choose **New Project**, select **Empty Project**, and click **Choose**. Open **Details** before clicking **Choose** if you want to set the starting tempo or time signature.
2. Choose **File > Save** and name the project `First Session`. Dōri saves it as a `.douri` project.
3. If you want a different playback device, open **Dōri > Settings > Audio…** and choose it under **Output Device**.

To continue an existing song instead, select it under **Recent** on the Start Screen or click **Open an existing project…** and choose the file. From the workspace, **File > Open…** also opens a saved project.

Use a starter **Project Template** when you want an instrument and routing setup instead of an empty session. Pick a template in **New Project**, audition the instruments, then save it under your own project name. The electronic starter includes a reverb return with a send already routed to it.

## Choose the look

Dōri opens in its own crimson theme, **Dōri (Crimson)**. Every active control — toolbar toggles, tabs, snap and follow keys, the Mixer's **Tracks** switch — takes its colour from the theme, while Solo stays amber, Mute slate blue, Record Arm red and the meters green so they never read as "selected".

For the earlier blue look or warm espresso/brass studio tones, open **Dōri > Settings > Appearance**, select **General**, and choose **Cobalt Dark (Blue)** or **Warm Analog** under **Theme**. You can also place custom `.toml` theme files in `~/.config/douri/themes/` (defining hex colors for `canvas_bg`, `panel_fill`, `chrome_bg`, `well_bg`, `accent_active`, `accent_hover`, `accent_pressed`, `accent_highlight`, `accent_tint`, `text_primary`, and `text_muted`; omitted fields fall back to defaults) and click **Reload Themes** or **Open Themes Folder** in **Settings > Appearance**. The choice is saved and applies the next time you open Dōri.

## Tour the workspace

| Where | What you'll use it for |
| --- | --- |
| Transport and LCD | Play, stop, record, and turn Cycle on or off. The readout shows the current position, tempo, and time signature. Drag the tempo value up or down to change BPM at the playhead. |
| Tracks Area | Each horizontal lane is a track. The blocks on the timeline are regions: a piece of audio, a phrase of notes, or a pattern. Click the ruler to place the playhead. |
| Inspector | Open **View > Show Inspector** or press `I` to see settings for the selected track and region. |
| Mixer | Open **View > Show Mixer** or press `X` to balance levels and pan, add effects, and see which tracks are making sound. |
| Bottom editor dock | Double-click a region to edit it. For a MIDI region, this opens the Piano Roll. **View > Show Editor** opens or closes the editor for the current selection. |

The LCD reads **Keep Tempo**. This release has no **Keep / Adapt / Auto** switch in the transport. To make the song follow a recording, use **Adapt Project Tempo** in the Smart Tempo Editor. To keep the song's tempo and fit a recording to it, use **Region Follows Project Tempo**. See [Fit a recording to the song](recording-and-arrangement.md#fit-a-recording-to-the-song) for both workflows.

### Command Finder

Open **Window > Command Finder** or press `Ctrl+Shift+P`. Type part of an action's name and press `Enter` to run the selected action. Search for **User Manual** to open this guide. You can also open it from **Help > User Manual** or by pressing `F1`.

## Play your first loop

1. Press `Enter` to go to the start. If your sample has a known BPM, set the LCD to that tempo before importing.
2. Choose **View > Show Media Browser**, select **All Files**, and browse to your loop. Drag it into the empty timeline below the existing track, with the pointer at bar 1. Dōri creates an Audio track with the loop on it.
3. Click the new region and choose **Navigate > Set Locators by Regions** (`Ctrl+U`). Dōri turns on Cycle and sets the highlighted ruler range to match the region.
4. Choose **Navigate > Play from Left Locator**. Listen for the loop to wrap back to its start. Press `Space` to stop and `Ctrl+S` to save.

If the playhead moves but you hear nothing, check the track's mute button, the track and output levels in the Mixer, and the selected **Output Device**. If the loop repeats cleanly but doesn't land on the beat grid, check its source BPM or [fit it with Smart Tempo](recording-and-arrangement.md#fit-a-recording-to-the-song).

To build on that loop, [record an audio take](recording-and-arrangement.md#record-audio) or [write a drum pattern](midi-and-instruments.md#build-a-pattern-in-the-step-sequencer).
