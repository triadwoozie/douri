# Recording and arrangement

[User guide home](README.md)

Use an Audio track for a microphone, guitar, or imported recording; a Software Instrument track for notes you play or draw; and an Aria track for lyrics sung by a voicebank. You can arrange all three on the same timeline. For sung parts, start in [Creating vocals with Aria](aria-vocals.md).

![Tracks Area with the ruler across the top, track controls on the left, and regions on the timeline](screenshots/arrangement.webp)

## Record audio

1. Connect your microphone or interface. Choose **Track > New Audio Track** and select the new track. Put the playhead where the take should start.
2. Open **View > Show Mixer** (`X`). In that track's **Input** slot, use **Input Device** if you need to change devices. Choose one input, such as **Input 1**, for a single mic or guitar. Choose an input pair, such as **Input 1-2**, for a stereo source.
3. Arm the track with **Record > Record Enable** or the `R` button on the track header. Play your loudest passage and check the meter. If it clips, turn down the input gain on your interface. Use headphones if you monitor the input through Dōri, or monitor on the interface to avoid hearing a delayed copy. For a lead-in, turn on the `1234` **Count-in** button in the transport.
4. Press `R` on the keyboard or click Record in the transport. Play your part, then press `Space` to stop. The take appears on the track as an audio region. Disarm the track, play the take back, and save the project.

Arm each Audio track you want to record in the same pass, and choose a different input for each source. If a take is silent, check the input channel, hardware gain, and your operating system's microphone access.

### Comp takes in a Take Folder

In **Settings > Recording**, set overlapping cycle recordings to **Create Take Folder (Default)**. Record several passes over the same Cycle range, then stop. You can also select overlapping takes on one track and choose **Edit > Pack Take Folder**.

Open the folder with the triangle on its header. With **Quick-Swipe Comping** enabled in **Settings > General**, drag across the phrase you want on a take lane. The highlighted spans show which take plays at each point. Swipe on another lane to replace just that span. Close the folder to work with the comp as a region. **Flatten Take Folder** keeps the chosen phrases; **Unpack Take Folder** brings the takes back out for separate editing. Keep an editable copy before flattening if you might want a different performance later.

## Record MIDI

1. Connect your MIDI keyboard, then select a Software Instrument track. If the track has no sound you want to play, [load an instrument](midi-and-instruments.md#choose-an-instrument) first.
2. Under **Dōri > Settings > MIDI…**, use **MIDI Input** to select the controller if needed. Without a controller, **Window > Show Musical Typing** opens a playable computer keyboard. Switch the window between **Keys** and **Pads** to play a four-by-four pad grid from C1: the pads use the bottom-left-first keys (`Z X C V`, `A S D F`, `Q W E R`, `1 2 3 4`), with `,` and `.` changing the sixteen-note bank, `-` and `=` changing velocity, and `Tab` for sustain. On a Drum Machine track the pads show its kit's names; on a Sampler track they play its notes. Use the transport buttons while that window has the keys.
3. Disarm any Audio tracks, arm the instrument track, and place the playhead at the start of the part. Click Record, play your notes, then click Stop. Double-click the resulting region to edit the take in the [Piano Roll](midi-and-instruments.md#write-and-edit-notes-in-the-piano-roll).

MIDI stores the notes you played. Change the track's instrument to try another sound without recording the performance again.

## Zoom and snap

- Use **Navigate > Zoom to Fit** to see the song, or press `Z` to fit the selection or all contents. `Ctrl+Left` and `Ctrl+Right` zoom the Tracks Area horizontally; `Ctrl+Up` and `Ctrl+Down` change vertical zoom.
- Use the **Snap** menu above the tracks to set the timing of edits. Choose **Bar** to move whole sections, **Beat** for beat-by-beat placement, or **Division** with a value such as `1/16` for tighter edits. **Smart** changes the snap interval with zoom. Turn **Snap to Grid** off (`Ctrl+G`) to place an edit by ear.
- **Snap Regions to Absolute Value** puts a region on the grid. **Snap Regions to Relative Value** keeps its offset. For example, use relative snapping to move an early pickup one bar without moving it onto the downbeat.

## Edit regions

Select one or more regions in the Tracks Area. Most edits use the Pointer Tool; choose another tool from the tool menu above the tracks when needed.

| To… | Do this |
| --- | --- |
| Move or copy | Drag the region body. Hold `Alt` while dragging for a copy. Drop it on a compatible track if you want it to play another sound or use another channel strip. |
| Trim | Drag the left edge or lower-right edge inward with the Pointer Tool. The upper-right corner is for looping. |
| Split | Select a region, put the playhead inside it, and choose **Edit > Split at Playhead** (`Ctrl+T`). For a cut at the pointer instead, use the **Scissors Tool**. |
| Repeat a region | Drag its upper-right loop handle to set how far it repeats. **Edit > Loop On/Off** (`L`) toggles looping, and **Edit > Repeat…** (`Ctrl+R`) makes separate copies you can edit. |
| Reverse audio | Right-click an audio region and choose **Reverse Region**. |
| Change colors | With regions selected, open **View > Show Colors** and choose one of the 24 swatches (three rows of eight). To make regions match their tracks, use **Edit > Color Regions by Track Color**. Without a region selected, a swatch colours the selected track; new tracks take their colour from the same palette. |
| Solo a part | Turn on `S` on a track to hear that track on its own. To listen to only one region while editing, choose the **Solo Tool**, then click and hold the region. Release to end the audition. |
| Fade an audio region | In the Region Inspector, set **Fade In** and **Fade Out**. With the **Fade Tool**, drag from an edge into the region instead. Use a short fade to soften an edit or a longer fade to bring a sound in or out. |

## Repeat a section and mark the song

1. Select the regions that cover the section and choose **Navigate > Set Locators by Regions** (`Ctrl+U`). The highlighted range above the tracks shows where Cycle will repeat. You can also drag across the Cycle strip at the top of the ruler to set a range by hand.
2. Choose **Navigate > Play from Left Locator** to hear it from the top. Press `C` to toggle Cycle when you're ready to play past the range.
3. Show the **Marker** lane with **Track > Show Marker Track**. Put the playhead at the start of the verse and choose **Navigate > Create Marker**. Double-click the marker's name to rename it. Add markers for the chorus and other sections as you arrange.

Use **Navigate > Go to Next Marker** or **Go to Previous Marker** during a session. **Set Locators by Marker and Enable Cycle** loops the marked section at the playhead.

## Chord Track and Session Players

Choose **Track > Show Chord Track** to open the global chord lane. Double-click an empty spot to add a chord at the snapped position, or double-click an existing chord to edit it. Set each chord's length so it covers the intended harmony.

Choose **Track > New Tracks…**, select **Session Player**, and pick **Drummer**, **Bass Player**, or **Keyboard Player**. Double-click the generated region to open its editor. Choose a style, then adjust controls such as complexity and intensity while the section plays. Enable **Follow Chords** in the region's editor for bass or keyboard parts that should follow the global progression. The player regenerates the part when you change the region or the chords it follows.

## Launch Live Loops cells

Click **Live Loops Grid** above the Tracks Area. Select a region on an audio or instrument track, then click an empty cell in that row or use **Copy Selected Region to Cell** from the cell menu. A cell is a copy, so editing or deleting the source region leaves the cell intact.

Click a filled cell to launch it, or use **Launch Scene** above a column to launch its filled cells together. During playback, launches are queued for the next bar. Click a playing cell to stop it, or use **Stop All Cells** to hand playback back to the arrangement. The grid and its clips are saved with the project.

## Fit a recording to the song

To recover a MIDI part from audio, right-click an audio region and choose the pitch-to-MIDI command for one clear melody, or **Convert Drum Transients to MIDI** for a rhythmic part. Both commands use native signal processing on the selected region's trimmed span, off the audio thread. Neither requires an ONNX model. Check the new notes against the original before quantizing or replacing the source.

### Smart Tempo

Start with a whole audio region. A region that plays only part of a recording, such as one side of a split, can't be analyzed for Smart Tempo.

For a [tagged loop](file-browser-and-export.md#use-tagged-loops-with-smart-tempo), choose the import tempo behavior before adding it. Dōri uses the recorded beat count when placing the loop.

![Smart Tempo Editor with detected beats above Adapt Project Tempo and Region Follows Project Tempo](screenshots/smart-tempo.webp)

1. Right-click the region and choose **Smart Tempo > Smart Tempo Editor…**. Wait for the detected BPM and beat markers. If the count is half or twice what you hear, use the tempo doubling or halving controls. Use **Downbeat** if the recording starts with a pickup.
2. Leave the project BPM as it is and click **Region Follows Project Tempo** to fit the recording to the song. If the recording sets the pace, click **Adapt Project Tempo** instead. Play it with the metronome or drums to check the result.
3. For a performance spread across several tracks, right-click an audio region and choose **Smart Tempo > Adapt Project Tempo to All Audio Regions**, or use **Analyse All Audio Regions** in the editor. Dōri listens to the unmuted, whole audio regions together and fits the project's beat grid to the performance. To stretch audio to a tempo already in the project, use **Region Follows Project Tempo** on each region that needs it.

### Tighten timing with Time Stretch

Right-click an audio region and choose **Time Stretch > Flex Mode**. Try **Rhythmic** for drums, **Monophonic** for a single-note bass or voice, or **Polyphonic** for chords. Then choose **Quantize Audio to 1/8** or **Quantize Audio to 1/16** in the same menu. Play back the result before moving on, especially if the part has swing.

Use **Show/Hide Flex** above the tracks to see the Flex markers. Drag a marker to move that hit without moving the whole region. Use **Time Stretch > Remove Flex Edits** to take the edits off the region.

### Tune a recorded vocal with Pitch Editing

1. For a single-note vocal take, select the audio region and choose **View > Show Flex Editor**. Wait for Dōri to find the notes in the **Crest** window.
2. Drag a note up or down to correct its pitch. For a pass across the whole take, use the region menu's **Pitch Editing > Correct Pitch to Key**; check the song's key before applying it.
3. Listen in context. If the tone of the voice changes too much with a pitch move, use **Pitch Editing > Keep Formants** when that option is shown. When formants are already preserved, the menu offers **Let Formants Follow Pitch**.

Use the [Mixer](mixing-and-effects.md) to balance the edited tracks, or [bounce the result](file-browser-and-export.md#bounce-a-mix-to-wav).
