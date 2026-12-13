# File Browser, projects, and audio export

[User guide home](README.md)

## Find and audition files

![Media Browser in Miller Column View with a selected WAV sample and its preview waveform in the footer](screenshots/media-browser.webp)

1. Choose **View > Show Media Browser**. Select **All Files** to browse folders or **Project** to see the files the current song uses.
2. In **All Files**, use **Computer / Drives**, **Home**, or **Current Project Folder** to get to a folder. **Current Project Folder** is available once the project has a location. Use the back and forward buttons or click a breadcrumb to move between folders.
3. In **List View**, double-click a folder to open it. Click a heading such as **Name** or **Date** to sort, or drag a column boundary to resize it. When tagged loops are in the list, you can also sort by **BPM**, **Key**, **Beats**, or **Tags**. In **Miller Column View**, click a folder once to show its contents in the next column. Clear the search and remove active conditions before switching to columns.

To find kick samples anywhere under the current folder, type `kick` in **Search**. Click **Show Search Conditions**, the plus beside the search box. Use **Add Condition** to make two **Extension** rules, `wav` and `flac`, and choose **any**. The file still has to match `kick`; **any** means it can match either rule. Choose **all** when a file must match every rule. Other conditions include **Kind**, **Name**, **Path**, **Size**, and **Modified Date**. Hiding the rows leaves the conditions active.

Select a supported audio file and click **Play Preview** in the footer. Click or drag the little waveform to skip ahead or back. Turn on **Auto-Preview** to hear files as you select them, or use **Stop Preview** to hear the song by itself again. Preview can play over the arrangement. It starts independently of the beat, so check the timing on a track before committing to a loop.

The three-dot **Browser Actions** menu has **Refresh** for files you just copied in and **New Folder** to organize samples. **Show in System File Manager** reveals the selected item or opens the current folder when nothing is selected. Hidden files and common cache folders are skipped by default. Choose **Show Hidden & System Files** if that's where you keep a library.

## Import and place media

- To place audio at the start of the bar containing the playhead, select an Audio track, choose a file in the Media Browser, and click **Import** or double-click it. Dōri creates an Audio track if the selected track can't accept audio.
- To set the position with the pointer, drag a file into the timeline lane of a compatible track. Drop it in the empty timeline below the tracks to make a new track. MIDI works with compatible instrument tracks; an SFZ dropped on an Instrument track changes that track's instrument.
- When the selected item is a folder or project, the footer button says **Open**. Opening a project replaces the session in the workspace instead of adding tracks to it.

In **Project**, check **Uses** and **Status** before moving or archiving files. **Missing** means Dōri can't find the file; **Unused** means no part of the song refers to it. **Remove Unused Entries** clears unused entries from the list. It does not delete files on disk or remove anything still used by the song.

The Media Browser can preview and import audio from Matroska `.mka` and `.mkv` files. Dōri selects the first supported audio stream even if the container lists video first. Importing the audio does not bring the video into the arrangement.

## Exchange timelines

Use **File > Import > Import .otio…** to bring in editorial cuts, clip boundaries, and markers. Dōri places them on the Arrangement Marker track and keeps their names, colors, and time positions. To place linked local audio as well, use **Import .otio with Audio…**. The audio stays trimmed to the editorial clips and overlapping clips are placed on separate lanes.

Choose **File > Export > Export .otio…** to write markers, tempo and frame-rate metadata, and audio regions with their source trims. Share the referenced recordings separately; an `.otio` file contains the edit, not the media.

For live exchange, choose **Dōri > Alloy Sync** and turn on the connection to a local Alloy session. The window shows the connection state, locked frame rate, and current timecode and frame. A timeline-protocol v1 peer can mirror transport and loop changes, exchange snapshots, and send marker edits. **Sync Markers** shares the current arrangement markers. **Import .otio…** and **Export .otio…** work without a connection. Older peers can use the legacy transport bridge; they do not receive live marker updates.

## Save User Loops and bookmarks

To reuse a beat or riff across songs:

1. Open **View > Show Library** and drag an audio or MIDI region from the timeline into the Library. Look for **Add to Loops Library** as you hover over it.
2. In **Add Region to Loops Library**, give it a name and pick **Loop** or **One-shot**. Add tags such as key or genre if they'll help you find it later, then click **Create**.
3. In **All Files**, open **User Loops** to find saved loops. Drag a loop into the arrangement to use it in a song. Keep the source audio accessible if a saved loop uses it.

To save a folder on disk, browse to it and choose **Browser Actions > Bookmark Current Folder**. Jump back from **Bookmarks**. Use **Browser Actions > Manage Bookmarks…** to change the order or remove a bookmark. Removing a bookmark leaves its folder and files in place.

## Use tagged loops with Smart Tempo

In the Media Browser, browse to tagged `.caf`, `.aiff`, or `.aif` loops. The browser reads tags without decoding the audio. Search by key, tempo, instrument, genre, or a descriptor such as `Grooving`. Preview a file from the footer as you would a WAV. A plain CAF or AIFF without loop tags still imports as audio when its encoding is supported.

Before importing or dropping a loop on an Audio track, open **Settings > General > Smart Tempo** and set **Tagged loop import**:

| Mode | What happens on import |
| --- | --- |
| Keep Tempo | The project tempo stays put. Dōri fits the loop's tagged beat count to the tempo map and renders any stretch in the background. |
| Adapt Tempo | An empty project takes the loop's BPM. In an existing arrangement, Dōri sets the source tempo at the drop point and keeps later tempo points. |
| Auto | The first loop sets the tempo in an empty project. In a project that already has material or tempo changes, the loop fits the existing tempo. |

Tagged one-shots keep their original duration and never set the project BPM. Dōri adds imported loops to **All Files > User Loops** with their tags. These entries refer to the source files, so keep those files where Dōri can find them.

## Import sample packs

Choose **Dōri > Sound Library > Open Sound Library Manager…**. Drop a `.zip` pack into the window, or click **Import ZIP…**. Dōri sorts supported audio into loops and one-shots, using embedded tags when available and the filenames for hints such as BPM and key. Browse the results under **All Files > User Loops**.

Click **Download recordings (2.2 GB)** in the manager to install the optional studio recordings. The download and extraction run in the background. You can use Dōri and its built-in instruments without installing this archive.

## Open, save, and recover projects

- **File > Save** writes the current `.douri` project. Use **File > Save As…** to switch to a new copy, or **File > Save A Copy As…** to make a copy and keep working on the original. Keep copies of the source recordings and any libraries the song uses when you move it to another computer.
- Use **File > Open…** or the **Open** button in **All Files** to edit a supported `.logicx` or `.band` bundle. **Save** writes compatible changes back into the bundle. Dōri keeps edits the native arrangement cannot represent in the `Douri/` sidecar inside the bundle and reports those limits on save. Keep the whole bundle, including the sidecar. Use **Save As…** to work in a separate `.douri` project. Check the open report for missing plugins or unsupported content before saving over an original.
- To add material from a bundle to an existing project instead, use **File > Import > Other Projects…**. This does not link the current project to the source bundle. Use **File > Import > Hydrogen Song…** to add a `.h2song` as a Drummer track. On a Drummer track, choose **Choose Hydrogen Drum Kit…** in the Inspector to load an `.h2drumkit` or its unpacked `drumkit.xml`.
- If Dōri offers an autosave copy at startup, read the project name and time and click **Recover**. Check the edits and recordings, then use **Save As…** if you want to keep your earlier save too. **Discard** deletes the recovery copy and its recordings. An autosave is a recovery point, not a replacement for saving as you work.

Saving a bundle with an imported multisample instrument writes its waveform files and an EXS mapping under `Sampler Instruments`. The mapping carries key and velocity ranges, sample bounds, and forward loops. Dōri embeds the mapping only when the strip already has a Sampler slot with a compatible map. Otherwise the save report lists the track and you can load the EXS map separately. The mapping does not carry the original synth, effects, or modulation.

## Bounce a mix to WAV

1. Play the mix and check **Stereo Out** for clipping. Make sure the parts you want aren't muted and no track is accidentally soloed.
2. Turn off Cycle to bounce from the start through the end of the arrangement. To bounce a section instead, turn Cycle on and set the locators around it. Leave room in the range for the end of the last note or an effect tail you need.
3. Choose **File > Bounce > Project or Section…**. Pick WAV or save the file with a `.wav` extension. This writes the mix with its processing. For a lossless compressed mix instead, choose FLAC.
4. Listen to the exported file from the beginning to the end. Check that the intended section, last note, and tails are present before sharing.

## Export tracks and stems

| To export… | What to do |
| --- | --- |
| One track | Select a track with regions and choose **File > Export > Track as Audio File…**. Save the WAV. It includes the track's effects and sends. |
| All track stems | Choose **File > Export > All Tracks as Audio Files…** and select an output folder. Dōri writes individual 24-bit WAV files for tracks with regions. Use a fresh folder to keep different exports apart. |

Track exports use the song's span so the files line up from the start when you bring them into another session. A group of stems can sound different from the full mix if effects react to several tracks together. Deliver the full mix alongside the stems when the recipient needs a reference.

### Separate the sounds in a recording

Select an audio region and open **Stem Splitter** from its contextual menu. Select **Vocals**, **Drums**, **Bass**, and **Other** as needed. Use the built-in separator or supply a compatible local `.onnx` waveform model. Dōri does not bundle or download model weights. Tract runs models in the background and requires 44.1 kHz stereo float input shaped `[1, 2, N]` and output shaped `[1, 4, 2, N]` in drums, bass, other, vocals order. A model can still fail if Tract does not support its operators. Keep the original region unchanged until the processed tracks appear.

### Export an arrangement or score

Choose **File > Export > Project as AAF…** for an audio edit. Dōri renders clips and writes an AAF with links to the generated WAV media. Keep the media directory alongside the AAF. This does not transfer editable instrument or effect instances.

Choose **File > Export > Score as MusicXML…** to share editable notation. Use [the Score Editor](midi-and-instruments.md#inspect-midi-events-or-read-a-score) to check the notes before exporting.

**File > Export > Score as LilyPond…** writes a `.ly` file with one staff per track, the tempo and time signature, and a MIDI block so LilyPond can engrave and play the score. **File > Export > Guitar Tab (ASCII)…** writes a plain-text tab for standard tuning; notes above fret 16 are left out.

### Exchange a session with DAWproject

**File > Export > Project as DAWproject…** writes a `.dawproject` ZIP with `project.xml`: tracks, MIDI clips and notes, audio clip file references, volume and pan automation, tempo, time signature and mixer levels. **File > Import > DAWproject…** reads the same material into a new project. Instruments, effects and sends have no portable description in this exchange and are not transferred. Keep referenced audio files in place (or beside the `.dawproject`) so imported audio clips can open.

### Keep project notes

Choose **View > Show Project Notes** to open the Note Pad. The text is saved with the project. It accepts Markdown headings, lists, quotes, rules, emphasis and inline code, and renders bracket tokens such as `[Cmaj7]` or `[D7sus4/G]` as chord chips in **Preview**. **Export ODT…** writes an OpenDocument Text file, and **Import ODT…** reads one back; both exchange the pad's plain text.

## Set up external controllers

Open **Settings > Synchronization**. OSC and MIDI controllers have separate **Apply** buttons. For note input from a performance keyboard, use [Settings > MIDI](recording-and-arrangement.md#record-midi) instead of the controller panel.

### OSC

Turn on **Enable OSC**. The default listen endpoint is `127.0.0.1:9000`. Set the feedback endpoint to your controller's receive host and port (`127.0.0.1:9001` by default), or set the port to `0` for input only. Click **Apply** and check the listening status before sending controls. OSC uses UDP without authentication. Keep it on loopback or a trusted local network; do not expose it to the internet.

| Address | Argument |
| --- | --- |
| `/transport/play`, `/transport/stop` | A trigger or a positive value. |
| `/transport/record`, `/transport/cycle` | A trigger toggles the state; `0` or `1` sets it. |
| `/transport/bpm`, `/transport/seek` | BPM or position in quarter-note beats from the start. |
| `/track/{n}/volume`, `/master/volume` | Fader position from `0` to `1`. |
| `/track/{n}/pan` | `-1` for left, `0` for center, `1` for right. |
| `/track/{n}/mute`, `/track/{n}/solo`, `/track/{n}/arm` | A trigger toggles the state; `0` or `1` sets it. |

Track `1` is the first track. Feedback uses the same addresses and sends the initial state and subsequent changes as floats. Seek feedback is sent on a seek or while stopped, not at every playback tick. OSC bundles apply on arrival.

For a custom control, select the track and macro or effect parameter under **OSC Learn**, click **Learn**, then send a float from `0` to `1` on an unused address such as `/desk/brightness`. Dōri saves the binding in the project. Effect bindings refer to the insert slot and parameter; review them if you rearrange effects. Use **Remove** to unbind a control. To record a move, put the track in [Touch, Latch, or Write](mixing-and-effects.md#write-automation-during-playback) and start playback.

### MIDI controller profiles

Turn on **Enable MIDI controller**, select the controller's **MIDI Input** and **MIDI Output**, then click **Apply**. Leave either port **Off** if you only need one direction. A port selected as the controller input is reserved for the profile and won't also play instrument notes.

The built-in **Eight-channel surface** uses MIDI channel 1. Faders are CC 16–23, pan is CC 24–31, and mute, solo, and arm are notes 40–47, 48–55, and 56–63. Notes 64 and 65 move one eight-track bank back or forward. Notes 66–69 are Play, Stop, Record, and Cycle. CC 70–77 adjust the selected track's macros, and CC 78 is master volume. Dōri sends changed values back to the surface: switches use `0` and `127`, and pan centers at `64`.

To use a different device map, select a `.toml` or `.json` file with **Choose Profile…**. Click **Apply** again when you edit that file. For example, this TOML maps one fader and a mute button. The button's LED receives a different CC from the note used for input:

```toml
name = "Small desk"

[[bindings]]
input = { kind = "cc", channel = 1, number = 16 }
target = "volume"
strip = 1

[[bindings]]
input = { kind = "note", channel = 1, number = 40 }
output = { kind = "cc", channel = 1, number = 40 }
target = "mute"
strip = 1
```

Use `cc` or `note` with channels `1` to `16` and numbers `0` to `127`. `volume`, `pan`, `mute`, `solo`, and `arm` use a `strip` from `1` to `8` in the current bank. `macro` also takes a `knob` from `1` to `8`; omit its `strip` to follow the selected track. Add `bank_next` and `bank_previous` bindings to move between banks. The other targets are `play`, `stop`, `record`, `cycle`, and `master_volume`. Switches toggle on press by default. Set `button = "momentary"` for mute, solo, arm, record, or cycle to release the state on button-up. Feedback defaults to the input address; use `output` to override it or `feedback = false` to turn it off for that binding.

See [supported formats](shortcuts-and-formats.md#supported-formats) for other ways to bring material in or share it.
