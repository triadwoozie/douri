# Piano Roll, Step Sequencer, and instruments

[User guide home](README.md)

Use the Piano Roll for a melody or a played take. Use the Step Sequencer when you want a pattern with a hit, note, or rest on each step. Both can play the instrument on the track.

## Choose an instrument

1. Choose **Track > New Software Instrument Track**. Select the track and open **View > Show Inspector** if it's hidden.
2. Open the instrument picker from the slot in the track Inspector or Mixer. On an occupied slot, use the arrow or right-click to change the instrument, or click the name to open its editor. For drums, choose **Drum Machine**. Play a few notes on a controller or open **Window > Show Musical Typing** (`Ctrl+K`) to audition it.
3. For an SFZ library, choose **Sampler > Load SFZ Instrument…** from the instrument slot. Pick the `.sfz` file and keep the sample files with it in their original folders. You can also drag the `.sfz` from the [Media Browser](file-browser-and-export.md#import-and-place-media) onto the Instrument track's timeline lane.

The same **Sampler** menu loads `.exs` instruments or opens an audio file in the Sample Player. To use a SoundFont, choose **Choose SoundFont…** in the instrument menu, load the bank, and select a preset. See [Using plugins](plugins.md#load-an-instrument-or-effect) to use a VST3 or CLAP instrument instead.

### Load a multisample instrument

Choose **Sampler > Load Multisample Instrument…** to bring the zones into the editable Sampler. Dōri reads `.sf2`, `.akp` keygroups, `.pgm` 64-pad programs in the 1.00/1.01 layout, `.xpm` programs, and `.gig` instruments with embedded PCM. For E-Mu `.sbk` and `.ebk` banks, Dōri accepts supported RIFF SoundFont layouts with embedded samples. Keep the linked audio alongside `.akp`, `.pgm`, and `.xpm` files. The import uses the first playable bank preset or instrument when none is specified. Hardware ROM samples, other E-Mu bank layouts, compressed GIG waves, and GIG extension files are not supported.

### Edit a sample in the Sampler

Click the filled **Sampler** slot, or choose **Edit Sampler…** in the instrument menu, to open the Sampler window. The mode row picks how the sample is mapped. **Classic** stretches one sample across the keys with a loop; **One Shot** plays it to its end on every key; **Slice** cuts it at its transients and maps each slice to a key; **Recorder** plays a recording made on the track. The four modes share the same controls; the ones a mode does not use (a loop in One Shot, for example) are greyed out.

Under the mode row, the sample row shows the file name with **‹ ›** arrows that step through the other audio files in its folder. **Load Sample…** opens another file, **Zoom** makes the waveform taller, and **Snap** rounds the handles to a zero crossing, a beat, or the visible grid. Click a file in the waveform to audition it, and double-click to reset the start and end handles.

The waveform shows the sample's peaks. Drag the blue **S** and **E** handles to set start and end, the amber handles to set **Loop Start** and **Loop End**, and the shaded band to see the loop. In Slice mode the detected slices appear as numbered lines. Under the waveform the **Main** view sets **Start**, **End**, **Fade In**, **Fade Out**, **Loop Start**, and **Loop End** as percentages; the **Detail** view adds the **Loop** mode and the **Level**, **Attack**, **Release**, and **Tune** controls. In Slice mode, **Sensitivity** changes how many transients are found, **Root Key** maps the first slice, and each slice key button auditions its slice.

The bottom strip holds the sample's **Root Key**, **Cents**, and **Tune**. **Playback** switches between **Forward** and **Reverse**. Turn on **Follow Tempo** to retune the playback rate to the project tempo, or type a **Speed** multiplier when it is off. Changes apply to the instrument on the track as you make them.

### Play a drum kit in the Drum Machine

A track loaded with **Drum Machine** opens a 4×4 pad grid, one page at a time. Click a pad to audition it; press **M** or **S** on a pad to mute or solo it. The bar under the pads opens the pad controls. **Kit Controls** selects the whole kit, where **Load Kit Folder…** loads a folder of one-shots onto the pads and **Reset Kit** returns the pads to their factory sounds.

With a pad selected, open **Q-Sampler Main** to see its wave with the same **Snap** and **Zoom** controls as the Sampler, plus **Root Key:**, **Playback:**, and **Tune:**. **Q-Sampler Detail** sets the pad's playback **Length**, **Tone**, and envelope. **Pad Controls** sets **Input Note**, **Output Note** (or **Same**), **Tune**, the **Choke Group**, and its **Send**, **Pan**, and **Level** on the track. **Reset Pad** and **Clear Sample** restore or empty the selected pad.

### Built-in synths and studio instruments

Choose **Alchemist** in the instrument slot and click the filled slot to open it. It has additive, spectral, granular, and virtual-analog sources. Drag the X/Y performance pads while playing to hear the patch's assigned modulation. Use the modulation matrix to route sources to parameters. **Import .logicx Patch…** reads supported Alchemist settings and routes from a project bundle. Check the import report and audition the patch, especially if it depends on external samples. Click **Load .wt Wavetable…** in Alchemist to import standard `vawt` 16-bit integer or 32-bit float `.wt` wavetable files (2–4096 samples per frame, 1–512 frames, 15-bit or full 16-bit integer scaling, optional trailing XML metadata) and save them with your project. The selected frame loops continuously through the active source's Sampler element as a single-cycle wavetable oscillator; pick another frame to pitch it across the keyboard, and the frames are stored inside the `.douri` project. The Wave Draw plug-in editor also has a **LOAD .WT** button that imports frame 0 into its drawn wave; the standalone desktop build's Wave Draw table API exposes the same resampling through `load_wt_frame`.

**Sculptor** models a vibrating string. Change the material and how the string is excited to move from plucked to sustained sounds. **Retro Poly** switches between analog, sync, wavetable, and FM modes. The dedicated models include **Mono One**, **Trio Synth**, **Ensemble Synth**, **Bass Mono**, **Poly Six**, and **FM Two**.

For keys, try **Physical Piano**, **Vintage Electric Keys**, **Pickup Clav** (a struck-string waveguide model with tangent key-release damping, adjustable mute bar, and **Brilliant**, **Treble**, **Medium**, **Soft**, and **Pickup A/B** switches), **Tonewheel Organ**, or **Tape Keys**. **Studio Piano**, **Studio Strings**, **Studio Horns**, and **Studio Bass** can play multisampled SFZ recordings. Install the optional recordings from the [Sound Library Manager](file-browser-and-export.md#import-sample-packs) if you want the recorded instruments; the built-in sounds work without the download.

### Electric Piano

Choose **Electric Piano** from the instrument slot menu, then click the filled slot to open its controls. Each note is a struck steel reed with seven bending modes, a hammer, an electrostatic pickup, and a speaker. **Hammer** sets the felt from soft to hard: a hard felt rebounds sooner and leaves the reed swinging further into the pickup's field, so the strike is brighter and has more bite; a soft felt is rounder. **Bark** drives the preamp into distortion. **Tone** opens the speaker cabinet from dark to bright, and **Tremolo** and **Tremolo Rate** move the preamp's gain so the volume and the timbre breathe together. **Mic** and **Mic Distance** place a virtual microphone across the speaker cone, from its edge to its centre and from close to far. **Mechanics** adds key/action and damper pad noise independently of the tone, pickup and amplifier stages. Each reed also has a deterministic per-key tuning, brightness and level spread, and low notes bend slightly sharp on hard blows. **Decay** sets how long the reeds ring, and **Level** trims the output. The dials can be moved while notes ring and are saved with the project; projects saved before **Mechanics** existed load with its default.

### Physical Piano

Choose **Physical Piano** in the instrument slot to open a physics-based piano model. The header selects the **Instrument Preset** (**Studio Grand**, **Concert Grand**, **Vintage Upright**, **Studio Grand Mono**), switches between the **Main** and **Details** views, and sets the quality to **Light**, **Balanced**, or **Full**.

The **Main** view shows the piano silhouette with its current lid state and pedal indicators (**Soft** = CC67 una corda, **Sost.** = CC66 sostenuto, **Sustain** = CC64). **Mechanics & Resonance** sets **Pedal Noise**, **Key Noise**, **Damper Release**, and **Sympathetic Resonance** as percentages of the modeled level. The **Mic Mixer** has **Main Volume** and three microphone faders with **On/Off** switches: **Stereo Mic A** (close stereo pair, hard left and right), **Stereo Mic B** (room stereo pair, hard left and right), and **Mono Mic** (centre omni), all after room and EQ.

The **Details** view opens **Hammer & Action** (**Felt / Hammer**, **Strike Point**, **Inharmonicity**, **Una Corda Shift**, **Half Blow**, **Repetition Time**) and **Body & Room** (**Soundboard**, **Frame**, and **Rim** switches plus **Lid** and **Room** presets), with the six-band **Output EQ** underneath. CC64 sustains with half-pedal support, CC66 holds sostenuto notes, and CC67 applies una corda. All settings are saved with the project. Changing tone, microphone, room, or lid settings rebuilds the engine in the background and swaps it in without cutting the notes already sounding; live dials such as mechanics and EQ apply immediately.

Philosopher's Stone is the standalone and plug-in edition of Alchemist. Run `cargo xtask package-philosophers-stone` to build `douri-philosophers-stone` and the CLAP and VST3 bundles in `target/philosophers-stone/`. The standalone app plays from Musical Typing or a MIDI input. The plug-ins expose their controls through the host's parameter interface.

## Write and edit notes in the Piano Roll

![Piano Roll with the note grid, quantize controls, and velocity lane](screenshots/piano-roll.webp)

1. Double-click a MIDI region to open its notes. To start from scratch, select a Software Instrument track, put the playhead where you want the phrase, and open **View > Show Piano Roll** (`P`). Click **Create MIDI Region** when the editor is empty.
2. Choose the **Pencil Tool** and click the grid at the pitch and time you want. Drag while drawing to set the note length. As an example, place one bass note on each beat of a bar.
3. Drag a note's body to move it in time or change its pitch. Drag either end to change its length. Hold `Shift` and click to select several notes, or drag a box with the Pointer Tool. Right-click a note to delete it, or select notes and press `Delete`.
4. In the lane beneath the notes, choose **Note Velocity** and drag a note's stem up for a stronger hit or down for a softer one. Try lowering the offbeats a little. The instrument determines how much the difference changes the sound.
5. Set **Time Quantize (classic)** to the smallest note value you want to line up. Select the notes and press `Q` with the pointer over the Piano Roll. Use **Swing** to loosen straight subdivisions, or **Scale Quantize** if you want to move pitches into a key and scale.

Play the result with the rest of your tracks. Undo or quantize fewer notes if straightening the timing takes away the groove.

### Edit per-note expression

In the Piano Roll **View** menu, choose **Note Expression** and select one note. Choose **Pitch Glide**, **Slide (CC74)**, or **Pressure**, then edit its curve. These curves follow the note when you move or resize it. Alchemist, Sculptor, and hosted CLAP instruments that understand note expression can play the changes independently on different notes. Overlapping notes at the same pitch in Alchemist share the engine's pitch-based release.

This is Piano Roll editing and playback. Dōri does not capture expression curves from live hardware MPE input.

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
