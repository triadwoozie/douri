# Creating vocals with Aria

[User guide home](README.md)

Aria sings the notes and lyrics you write. Use it for a lead you can rewrite without recording another take, or to try a harmony against a melody. To tune a performance you recorded with a microphone, use [Pitch Editing](recording-and-arrangement.md#tune-a-recorded-vocal-with-pitch-editing) instead.

## Start a vocal part

1. Click the plus button above the track headers. In **Create New Track**, choose the **MIDI** card, open its sound-type menu, select **Vocal**, and click **Create**. Dōri adds an Aria track and opens the **Voicebank & Sequence Manager**.
2. Install and select a bank using the steps below. Close the manager, select the Aria track, and put the playhead in the bar where you want the first phrase.
3. Choose **View > Show Editor** if the bottom editor is hidden. In the **Aria** tab, click **Create Aria Region**. To return to it later, double-click the region on the timeline.
4. Choose the **Pencil Tool**. Click the note grid to place a note, or drag as you draw to set its length. Use the Pointer Tool to move a note or drag its right edge to change the duration.

## Install and select a voicebank

1. Open **Window > Aria** to show the **Voicebank & Sequence Manager**. Choose **Choose Voicebank…** for an unpacked sample-based bank with `oto.ini` files, or **Choose Voicebank Archive…** for a `.zip` or `.uar` archive. Select the top folder of a bank, not an individual sample. Use a bank you're licensed to use in your song.
2. Under **Installed Voicebanks**, click its name. **Test Voice** auditions it. With a region open, you can also pick a bank from the Aria toolbar or from **Voicebank** in the editor's **Inspector**.
3. If the bank has more than one tone or singer setting, use **Voice Color** in the Aria Inspector to choose one. Leave it on **Default** if you aren't sure. Play back a phrase before assigning different colors to different regions.

The manager also recognizes ONNX voicebank packages. You can install and select one the same way, but model-only banks do not sing in this release. For audible playback in Dōri, use a sample-based bank. Wait for **Ready** after edits. If a particular syllable is silent, check that the bank has a matching sound and try an explicit phoneme.

## Enter lyrics and fix pronunciation

![Aria editor showing a vocal phrase with lyrics on its notes, the Inspector, and the lower parameter lane](screenshots/aria-editor.webp)

- With the Pointer or Pencil Tool, double-click a note and type a syllable in **Lyric**. Press `Tab` to edit the next note or `Shift+Tab` to move back. Press `Enter` to close the text box.
- To enter a line at once, select notes, choose **Functions > Batch Lyrics** in the Aria editor, and type the syllables separated by spaces. Click **Apply**. The words go onto the selected notes in time order, or onto the whole region if no notes are selected.
- If a bank sings the wrong sound, use **Phoneme** to enter the label used for that sound in the bank. Use **Phonemizer** in the Aria Inspector to choose how Dōri turns lyrics into sounds; try **Auto** first.

## Shape pitch, vibrato, and timing

Choose **Curve Tool** in the Aria toolbar and turn on **View > Pitch Bend** in that editor if the line is hidden. Start a small scoop just below the center of a note and bring it back to pitch:

1. With **Nodes** selected above the lower lane, place a few pitch points on the note. A point above its center raises the pitch; a point below it lowers the pitch.
2. For a hand-drawn bend, choose **Freehand** and drag across the note. In the lower lane you can also choose **Pitch Bend** from the parameter menu and draw there. Use **Functions > Clear Curve** when you want to start over on selected notes.
3. For a held note, select it and choose **Functions > Vibrato**. Drag **Vibrato Length** horizontally to change where the vibrato begins. Drag **Vibrato Depth** vertically to change how wide it is. Drag the small **Vibrato Period** dot to change how quickly the vibrato cycles; a shorter period sounds faster and more nervous. Try a shallow vibrato near the end of a long syllable. Hover any handle to read its exact value, including the vibrato's duration in milliseconds.

Clicking a note's row on the ruler moves the playhead there and selects the note, so you can audition a single note without leaving the keyboard. The note row is also where the click sounds the selected phoneme when **Audition** is on.

For a sample-based bank, turn on **View > Voicebank Timing** in Aria and select a note with a recognized phoneme. Zoom in if the handles are close together.

| Control | What you hear |
| --- | --- |
| **Pre** | Drag horizontally to change how far before the note the syllable begins. Use it when a consonant lands too early or too late. The handle shows the timing as heard, after the consonant stretch. |
| **Ovl** | Drag horizontally to change how the start of the syllable overlaps the preceding sound. Listen across the join to avoid a gap or smear. |
| **Vel** timing handle | Drag the amber **Consonant Velocity** dot vertically to change the consonant's delivery. This is separate from the note's **Velocity** setting. |

The **Inspector** strip above the note grid also edits **Pre** and **Ovl** precisely in milliseconds, plus **Cons** for consonant velocity and **Tune** for a per-note detune in cents. Imported `.ust` and `.ustx` files carry their own preutterance, overlap, consonant velocity and expression settings into these fields.

## Shape expression and write a harmony

Turn on **Inspector** in the Aria toolbar. Turn **EXP** for expression level, **AIR** for breathiness, **CHA** for tone, and **ATK** for the strength of the note's start. With notes selected, the knobs change those notes. With nothing selected, they set the defaults for the region. For changes during a held note, choose a parameter in the lower lane and draw a curve.

Every note keeps its own curves, so expression, vibrato and timing survive when the phrase is re-rendered. Dōri caches each rendered phrase; when you change a phrase only that phrase is re-sung, and switching between takes reuses the cached sound instead of re-rendering the whole region.

To write a harmony, create a second vocal track and phrase. In the Aria editor on the harmony track, choose **View > Ghost Track** and select the lead track. Its notes appear behind your harmony as a guide. Adjust the harmony at phrase endings by ear, then select **None** in the same menu to hide the guide.

## Import or export a vocal sequence

1. To bring in a `.ust` or `.ustx`, open **Window > Aria** and choose **Import Sequence…**. If an Aria region is open for editing, the import replaces its notes. If no region is targeted, Dōri creates a region, and a vocal track if one is needed. Leave the project's other tracks at their current tempo and listen for the imported phrase's timing.
2. Assign a voicebank to the imported part and check the lyrics, pitch, and joins before saving the project. Tempo changes, preutterance, overlap, consonant velocity and expression settings in the file are imported with the notes.
3. To share a vocal part for further editing, select its region, open **Window > Aria**, and choose **Export UST…** or **Export USTX…**. This shares the selected region as a sequence for a compatible editor, including tempo changes inside the region and the per-note timing and expression settings; it does not include the voicebank or the recorded result. Pitch and vibrato curves are written in the file's own timing, so they stay aligned at any tempo.

For someone who needs the sound of the vocal, [export the track as WAV](file-browser-and-export.md#export-tracks-and-stems).
