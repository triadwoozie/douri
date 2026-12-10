# Piano Roll, Step Sequencer, and instruments

[User guide home](README.md)

Use the Piano Roll for a melody or a played take. Use the Step Sequencer when you want a pattern with a hit, note, or rest on each step. Both can play the instrument on the track.

## Choose an instrument

1. Choose **Track > New Software Instrument Track**. Select the track and open **View > Show Inspector** if it's hidden.
2. Open the instrument slot in the track Inspector or the Mixer. Choose a built-in sound. For drums, choose **Drum Machine**; for a pitched pattern, choose a synth or keyboard sound. Play a few notes on a controller or open **Window > Show Musical Typing** (`Ctrl+K`) to audition it.
3. For an SFZ library, choose **Sampler > Load SFZ Instrument…** from the instrument slot. Pick the `.sfz` file and keep the sample files with it in their original folders. You can also drag the `.sfz` from the [Media Browser](file-browser-and-export.md#import-and-place-media) onto the Instrument track's timeline lane.

The same **Sampler** menu loads `.exs` instruments or opens an audio file in Quick Sampler. To use a SoundFont, choose **Choose SoundFont…** in the instrument menu, load the bank, and select a preset. See [Using plugins](plugins.md#load-an-instrument-or-effect) to use a VST3 or CLAP instrument instead.

### Built-in synths and studio instruments

Choose **Alchemist** in the instrument slot and click the filled slot to open it. It has additive, spectral, granular, and virtual-analog sources. Drag the X/Y performance pads while playing to hear the patch's assigned modulation. Use the modulation matrix to route sources to parameters. **Import .logicx Patch…** reads supported Alchemist settings and routes from a project bundle. Check the import report and audition the patch, especially if it depends on external samples.

**Sculptor** models a vibrating string. Change the material and how the string is excited to move from plucked to sustained sounds. **Retro Poly** switches between analog, sync, wavetable, and FM modes. The dedicated models include **Mono One**, **Trio Synth**, **Ensemble Synth**, **Bass Mono**, **Poly Six**, and **FM Two**.

For keys, try **Vintage Electric Keys**, **Pickup Clav**, **Tonewheel Organ**, or **Tape Keys**. **Studio Piano**, **Studio Strings**, **Studio Horns**, and **Studio Bass** can play multisampled SFZ recordings. Install the optional recordings from the [Sound Library Manager](file-browser-and-export.md#import-sample-packs) if you want the recorded instruments; the built-in sounds work without the download.

## Write and edit notes in the Piano Roll

![Piano Roll with the note grid, quantize controls, and velocity lane](screenshots/piano-roll.webp)

1. Double-click a MIDI region to open its notes. To start from scratch, select a Software Instrument track, put the playhead where you want the phrase, and open **View > Show Piano Roll** (`P`). Click **Create MIDI Region** when the editor is empty.
2. Choose the **Pencil Tool** and click the grid at the pitch and time you want. Drag while drawing to set the note length. As an example, place one bass note on each beat of a bar.
3. Drag a note's body to move it in time or change its pitch. Drag either end to change its length. Hold `Shift` and click to select several notes, or drag a box with the Pointer Tool. Right-click a note to delete it, or select notes and press `Delete`.
4. In the lane beneath the notes, choose **Note Velocity** and drag a note's stem up for a stronger hit or down for a softer one. Try lowering the offbeats a little. The instrument determines how much the difference changes the sound.
5. Set **Time Quantize (classic)** to the smallest note value you want to line up. Select the notes and press `Q` with the pointer over the Piano Roll. Use **Swing** to loosen straight subdivisions, or **Scale Quantize** if you want to move pitches into a key and scale.

Play the result with the rest of your tracks. Undo or quantize fewer notes if straightening the timing takes away the groove.

## Inspect MIDI events or read a score

Select a MIDI region and choose **View > Show List Editors** (`D`). Use the Event List to inspect exact positions and values, including MIDI controllers and system-exclusive data. Use the Piano Roll when you need to see a phrase's pitches and duration together.

Choose **View > Show Score Editor** to read the selected MIDI part on a staff. The score follows the region's notes. Choose **File > Export > Score as MusicXML…** to continue editing the project's notation in another application. The export carries notes and notation data, not audio.

## Build a pattern in the Step Sequencer

![Step Sequencer with the Edit menu set to Velocity / Value and a 16-step drum pattern](screenshots/step-sequencer.webp)

1. Select an Instrument track loaded with **Drum Machine** or a pitched instrument, and put the playhead at the bar where the pattern should start. Choose **Track > New Pattern Region**.
2. Double-click the Pattern region to open the Step Sequencer. Choose **16 Steps** for a short pattern. With **Edit** set to **Velocity / Value**, click cells to add hits. Click a lit step again to clear it. The separate **On/Off** button stops or restores playback of the whole pattern.
3. For a basic beat, put kick hits on steps 1 and 9 and snare hits on 5 and 13. Add closed hi-hats on every other step. Use **Add Row** if you need another drum or pitch.
4. Drag up or down on a lit step to change its velocity. For a synth pattern, use the pitched rows and turn on steps for the notes you want. In the Step Sequencer Inspector, use **Pattern > Gate** to change how long the steps sound. Listen with Cycle on while you adjust the groove.
5. To edit the finished part note by note, use **Convert to MIDI Region**. Duplicate the region before converting if you want to keep the editable pattern.

## Bring in or share MIDI

- To bring in a MIDI file as new parts, use **File > Import > MIDI File…** and choose a `.mid`, `.midi`, or `.smf` file. Dōri can create multiple tracks from a file with multiple parts.
- To place a MIDI file at a particular point, drag it from the [Media Browser](file-browser-and-export.md#import-and-place-media) into a compatible track's timeline lane. Dropping below the existing tracks makes new tracks as needed.
- To share a phrase, select its MIDI region and choose **File > Export > Selection as MIDI File…**. With no region selected, the same command writes the project's MIDI. A `.mid` file carries the notes, not the track's audio. [Export WAV](file-browser-and-export.md#bounce-a-mix-to-wav) if the recipient needs to hear your instrument and effects.
