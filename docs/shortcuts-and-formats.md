# Keyboard shortcuts and supported formats

[User guide home](README.md)

## Default keyboard shortcuts

These keys use **Dōri (Default)** on Linux and Windows. Click outside a text field or close a dialog before using transport or editing keys. Some editing keys act on notes instead of regions when the pointer is over the Piano Roll. While **Musical Typing** has the keyboard, use the transport buttons.

### Projects and workspace

| Action | Keys |
| --- | --- |
| New project | `Ctrl+N` |
| Open project | `Ctrl+O` |
| Save | `Ctrl+S` |
| Save As | `Ctrl+Shift+S` |
| Quick Snapshot | `Ctrl+Alt+S` |
| Quit Dōri | `Ctrl+Q` |
| Command Finder | `Ctrl+Shift+P` |
| User Manual | `F1` |
| Open Collaborate window | `Ctrl+Shift+G` |
| Show or hide Inspector / Library / Mixer | `I` / `Y` / `X` |
| Show or hide the selected region's editor / Piano Roll | `E` / `P` |
| Open Piano Roll in the editor dock | `Ctrl+4` |
| Show or hide List Editors / Macro Controls | `D` / `B` |
| Switch Record / Mix mode | `Ctrl+Shift+L` |
| Show Musical Typing | `Ctrl+K` |
| Quick Help / Quick Help Window | `Shift+/` / `Alt+Shift+/` |
| Bigger interface / smaller interface / actual size | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |

### Playback, Cycle, and markers

| Action | Keys |
| --- | --- |
| Start or stop playback | `Space` |
| Stop / go to beginning | `0` / `Enter` |
| Rewind / forward | `,` / `.` |
| Fast rewind / fast forward | `Shift+,` / `Shift+.` |
| Record | `R` |
| Play from selection | `Shift+Space` |
| Go to position | `/` |
| Toggle Cycle | `C` |
| Set locators by selected regions and enable Cycle | `Ctrl+U` |
| Go to left / right locator | `Ctrl+Shift+,` / `Ctrl+Shift+.` |
| Create marker / create without rounding | `Alt+'` / `Ctrl+Alt+'` |
| Create markers by regions | `Alt+Shift+'` |
| Previous / next marker | `Alt+,` / `Alt+.` |
| Go to marker number | `Alt+/` |
| Set locators by marker and enable Cycle | `Ctrl+Alt+C` |

To move both locators without changing the length of the Cycle range, choose **Navigate > Move Locators Forward by Cycle Length** or **Move Locators Backward by Cycle Length**. These actions have no default shortcut on Linux or Windows.

### Tracks, regions, and notes

| Action | Keys |
| --- | --- |
| New Tracks | `Ctrl+Alt+N` |
| New track with duplicate settings | `Ctrl+D` |
| Rename track / delete track | `Shift+Enter` / `Ctrl+Delete` or `Ctrl+Backspace` |
| Create Track Stack | `Ctrl+Shift+D` |
| Toggle track mute / solo | `M` / `S` |
| Show Global Tracks / Show Hidden Tracks / Hide Track | `G` / `H` / `Ctrl+H` |
| Zoom horizontally out / in | `Ctrl+Left` / `Ctrl+Right` |
| Zoom vertically out / in | `Ctrl+Up` / `Ctrl+Down` |
| Fit the selection or all contents | `Z` |
| Snap to Grid | `Ctrl+G` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Cut / copy / paste / delete | `Ctrl+X` / `Ctrl+C` / `Ctrl+V` / `Delete` |
| Select all / deselect all / invert selection | `Ctrl+A` / `Shift+D` / `Shift+I` |
| Select all following regions / only those on the same track | `Shift+F` / `Ctrl+Shift+F` |
| Select regions inside locators | `Shift+L` |
| Select muted / overlapping regions | `Shift+M` / `Shift+O` |
| Select similar / equal / same-colored regions | `Shift+S` / `Shift+E` / `Shift+C` |
| Select previous or next region | `Left` / `Right` |
| Select previous or next track | `Up` / `Down` |
| Add the neighboring region or track to the selection | `Shift` with an arrow key |
| Split at Playhead / Join | `Ctrl+T` / `Ctrl+J` |
| Set region start / end to playhead | `Ctrl+[` / `Ctrl+]` |
| Nudge left / right | `Alt+Left` / `Alt+Right` |
| Shuffle left / right within selection | `Alt+[` / `Alt+]` |
| Set nudge value to tick / division / beat / bar | `Ctrl+Alt+T` / `Ctrl+Alt+D` / `Ctrl+Alt+B` / `Ctrl+Alt+M` |
| Move to playhead | `;` |
| Repeat / toggle region loop | `Ctrl+R` / `L` |
| Rename regions / toggle region mute | `Shift+N` / `Ctrl+M` |
| Show Colors / Color Regions by Track Color | `Alt+C` / `Alt+Shift+C` |
| Quantize selected events | `Q` |
| Bounce Regions in Place | `Ctrl+B` |
| Convert Regions to New Audio Files | `Ctrl+Alt+F` |
| Edit next or previous Aria lyric (in the lyric box) | `Tab` / `Shift+Tab` |

## Supported formats

| Material | Formats | Where to use them |
| --- | --- | --- |
| Dōri projects | `.douri`; older `.prowave` projects can open | **File > Open…**; save work as `.douri`. |
| Other project bundles | `.logicx`, `.band` | **File > Open…** to edit and save the bundle, or **File > Import > Other Projects…** to add its material to your session. See [bundle saving and sidecars](file-browser-and-export.md#open-save-and-recover-projects). |
| Audio imports | WAV (`.wav`, `.wave`), AIFF (`.aif`, `.aiff`, `.aifc`), `.flac`, `.mp3`, `.caf`, Ogg (`.ogg`, `.oga`), `.opus`, `.m4a`, `.mka`, and audio in `.mp4` and `.mkv` | **File > Import > Audio File…** or drag into the Tracks Area. If a file won't open, try an uncompressed WAV copy. |
| Editorial timelines | OpenTimelineIO (`.otio`) | Import cuts and markers, optionally with local audio, or export the arrangement. See [Exchange timelines](file-browser-and-export.md#exchange-timelines). |
| Audio loops and packs | Tagged CAF/AIFF, `.zip`, REX (`.rx2`, `.rex`) | [Place Tagged Loops with Smart Tempo](file-browser-and-export.md#use-tagged-loops-with-smart-tempo), [import a ZIP pack](file-browser-and-export.md#import-sample-packs), or use **File > Import > REX Loop…**. |
| Audio exports | `.wav`, `.flac`, `.aaf` | **File > Bounce** for the mix, or **File > Export** for individual tracks or a [linked AAF arrangement](file-browser-and-export.md#export-an-arrangement-or-score). |
| MIDI | `.mid`, `.midi`, `.smf` in; `.mid` out | **File > Import > MIDI File…** or **File > Export > Selection as MIDI File…**. |
| Notation | `.musicxml`, `.xml`, `.mxl` in; MusicXML, LilyPond (`.ly`) and ASCII guitar tab out | **File > Import > MusicXML Score…**, or **File > Export > Score as MusicXML…**, **Score as LilyPond…**, **Guitar Tab (ASCII)…**. |
| Session exchange | DAWproject (`.dawproject`) in and out | **File > Import > DAWproject…** or **File > Export > Project as DAWproject…**. Tracks, clips, notes, tempo, automation and mixer levels travel; instruments and effects do not. |
| Project notes | OpenDocument Text (`.odt`) out and in; Markdown with `[Chord]` tokens in the pad | **View > Show Project Notes**. Use **Preview**, **Export ODT…** and **Import ODT…** in the Note Pad. |
| Software instruments | `.sfz`, `.exs`, SoundFont (`.sf2`), supported `.sbk`, `.ebk`, `.akp`, `.pgm`, `.xpm`, and `.gig` | [Load a sampler instrument or SoundFont](midi-and-instruments.md#choose-an-instrument). Keep required samples with their library. The Media Browser also recognizes `.sf3`; use `.sf2` if the bank won't load. |
| Vocal sequences | `.ust`, `.ustx` in and out | **Window > Aria**. Import a phrase or export the selected part in the [Voicebank & Sequence Manager](aria-vocals.md#import-or-export-a-vocal-sequence). |
| Voicebanks | Sample-based voicebank folders with `oto.ini`, `.zip` or `.uar` archives; model-only banks are recognized but do not sing | [Install and select a voicebank](aria-vocals.md#install-and-select-a-voicebank). |
| Drum songs and kits | `.h2song`, `.h2drumkit` | [Import a Hydrogen song or kit](file-browser-and-export.md#open-save-and-recover-projects). |
| Plugins | `.vst3`, `.clap`, `.lv2`, LADSPA | See platform requirements and scan paths in the [Plugin Manager guide](plugins.md#add-a-scan-folder). |
