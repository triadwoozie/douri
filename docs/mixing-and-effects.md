# Mixing, routing, and effects

[User guide home](README.md)

Open **View > Show Mixer** (`X`). Start with the busiest section of the song in Cycle so you can hear each change against the same passage.

## Balance the tracks

![Mixer with track faders, live meters, and Hall Reverb and Echo Aux returns](screenshots/mixer.webp)

1. Use each channel's fader to set its level. Pull loud tracks down until the quieter parts are clear. Leave room on **Stereo Out** for the moments when several tracks peak together.
2. Turn the pan knob to place a sound left or right. Try leaving bass and lead vocals near the center, then pan supporting parts until they stop masking one another.
3. Use `M` on a strip to mute it and `S` to solo it. Solo is useful for finding noise or an unwanted resonance. Turn solo off again to judge the part in the mix.
4. Watch the track and output meters during the loudest passage. If the output clips, lower the levels feeding it. A fader at `0 dB` means no gain change; it doesn't mean the signal is at the clipping point.

### Check loudness and K-System metering

Choose **Window > MultiMeter**. Click **Reset**, then play the song from the start to measure **Integrated Loudness** in LUFS. Check **True Peak** for peaks that can clip between samples. **Momentary** and **Short-term** help you spot a line or section that jumps out.

For K-System readings, choose **K-20**, **K-14**, or **K-12** under **K-Scale**. A larger number leaves more headroom above the meter's reference point. The switch changes the meter scale, not the level of the mix. Check the loudness and peak limits required where you plan to deliver the track.

## Monitor in surround

On the output strip, open **Surround Panner** and select **5.1** or **7.1**. Open the panner on an individual strip to place that sound on the X/Y field. The output panner adjusts the listening position for the mix. The output order is front left, front right, center, LFE, rear left, rear right, then side left and side right in 7.1. The LFE position is reserved; Dōri does not synthesize an LFE feed.

Set up the multichannel device or aggregate in your operating system and select that output in Dōri. On a stereo device the mix folds down. Choose **Binaural** for headphone monitoring. The strip effects and sends process the stereo signal before surround placement.

## Route a bus or add a send

The **Output** slot sends the whole channel to **Stereo Out** or to a bus. A **Send** makes a copy of the channel while its main output keeps playing. A bus feeds an Aux channel, where you can add effects and control the return level.

For a shared echo or reverb:

1. In a track's Mixer strip, click an empty send slot and select a free bus, such as **Bus 1**. Dōri makes an Aux return for that bus if one doesn't exist.
2. On the Aux, add a delay or reverb in an **Audio FX** slot. Set the effect's mix to wet so the Aux carries the effect, then bring down the return fader.
3. Use the send's small knob to set how much of the source reaches the Aux. Use the Aux fader to set how loud the combined return is. Add sends to the same bus from other tracks to share the effect.
4. Sends follow the source fader by default. For a send whose level should stay put when you move the source fader, open its bus menu and choose **Pre Fader**. Choose **No Send** to remove it.

### Split a track across two buses

For dual-bus split routing, set up two branches on Aux strips and balance them with the return faders.

- **Parallel split:** Leave the source output on **Stereo Out** for a dry path. Send copies to two unused buses, using one Aux for heavy compression and the other for an effect such as delay. Start with both returns down and raise them to taste. Turn down the send to a branch if its effect is being driven too hard.
- **Crossover split:** Route the source's **Output** to one free bus, and add a send to a second bus with **Pre Fader** off. The source no longer goes straight to **Stereo Out**. On the first Aux, use **Channel EQ** to cut the highs; on the second, use it to cut the lows around the same frequency. Start with the Aux levels matched and bypass other effects while you listen to both returns. Adjust the filters and levels if the crossover sounds thin or boomy, then add the processing you want on each band.

## Make a change over time

1. Select the track and choose **Mix > Show Automation**. Set **Parameter** to **Volume** for a fade, or choose **Pan**, a send, or an effect control.
2. Click in the graph to add points. For a fade, put the first point where the current level should hold and a lower point where the fade should end. Drag a point to adjust its time or value. Drag the diamond between points to bend the change.
3. Choose **Read** under **Mode** and play through the change. Right-click an unwanted point to remove it. Use **Clear Lane** only if you want to remove every point for that parameter.

### Write automation during playback

| Mode | What happens while the song plays |
| --- | --- |
| Read | Existing points play back. Dōri does not write new points. |
| Touch | Dōri writes while you move a control, then returns to the existing curve when you release it. |
| Latch | After the first move, Dōri keeps writing the last value until playback stops. |
| Write | Dōri writes over the selected lane from the start of playback, even before you move the control. |

Choose **Touch** for a short correction. Use **Latch** when the new level should stay put after you release the fader. Switch back to **Read** after the pass, especially after using **Write**. [OSC Learn and MIDI controllers](file-browser-and-export.md#set-up-external-controllers) can write the same automation.

## Shape the sound with built-in effects

Click an empty **Audio FX** slot and search for the effect by name. Click the middle of an occupied slot to bring up its controls. Compare your settings with **Bypass** at a similar loudness so the louder version doesn't automatically sound better.

### Reuse a channel strip

Select a track and open **Channel Strip Presets** in the Inspector. Save the strip to keep its instrument, MIDI FX, audio inserts, and macro assignments together. Load that preset on another track to reuse the chain. Keep any external recordings and plug-ins that the preset references available. On a factory-mapped synth or Guitar Board, open **Macro Controls** for eight assigned sound controls. Use MIDI Learn there to assign a hardware control.

### 8-band Channel EQ

![Channel EQ with its eight bands, frequency graph, and output meter](screenshots/channel-eq.webp)

Start with a filter: cut lows to remove rumble on a vocal or cut highs to tame a bright return. For a single harsh frequency, narrow a bell band and move it until you hear the problem clearly, then cut it. Use wide, small moves for tone. Keep an eye on the output meter after boosting several bands.

In **EQ Curve**, select **Vintage** for the classic shelf and bell voicing, or **Passive** for passive boost and attenuation controls. The **Dynamic EQ** controls let a band cut only when its key signal crosses the threshold. Choose **Internal** for the strip itself or a bus in **Side Chain**. A bus with no signal will not trigger a cut.

### Compressor

Put **Compressor** on a track with uneven peaks. Lower **Threshold** until the meter shows gain reduction on the loud words or hits, and use **Ratio** to set how strongly they are held back. A slower attack can let the first part of a drum hit through. Set the release so gain recovers before the next hit, then match the bypassed level with makeup gain.

The multi-model faceplate has circuit buttons such as **Studio VCA** and **Vintage Opto**, plus **Meter** and **Graph** views. In this release, the circuit buttons change the highlighted selection only. Use the compression controls and gain-reduction reading to set the sound.

Use **Multiband Compressor** when you want to compress different frequency ranges separately. Turn on **Four Bands** to add the top band, set **Upper Crossover**, and adjust the top threshold, ratio, and gain. Compare with bypass at matched levels and listen for changes at the crossovers.

### Plumbline

Insert **Plumbline** on a single-note vocal. Set **Key** and **Scale** for the song, then adjust **Retune Speed**. Start with a slower setting to preserve the slides between notes. Turn it faster if you want the notes to lock in sooner. Use **Humanize** to ease the correction on held notes and **Mix** to blend the result with the original.

For an individual note that keeps landing wrong, use [Pitch Editing](recording-and-arrangement.md#tune-a-recorded-vocal-with-pitch-editing) on the region.

### Tape Delay

Put **Tape Delay** on an Aux for a shared echo, or on a track for repeats that belong only to that part. Set the delay time to leave space between phrases and raise feedback until you hear the number of repeats you want. Keep the repeat level low while you set feedback. On an insert, use the effect's mix control to let the original part through.

### Guitar amp and pedalboard

Put **Guitar Board** before **Guitar Amp** in two Audio FX slots on a guitar track. Switch pedals in or out and set their controls on the board. In Guitar Amp, choose the amp, **Tonestack** voicing (nineteen 3-band passive RC circuits, from **Clean American**, **Tweed** and **Class-A Chime** to **British Crunch**, **British Stack**, **Modern Rectifier**, **High-Gain Lead**, **Boutique Lead**, **Solid-State Clean** and the bass voicings), and cabinet, then adjust gain, tone, and output. Each voicing is modeled from its own passive resistor/capacitor network with a bilinear transform, so the Bass, Mid and Treble controls interact the way they do in a passive stack and the active coefficient updates are smoothed so knob moves do not click. Start at a low output level and compare the result with bypass. You can use either insert by itself.

The amp editor stacks the **Amp Head** directly over a unified **Cabinet** unit. Switch the **Amp Head** between **Modeled** (amp model selector, nineteen passive RC **Tonestack** voicings, **Gain**, **Bass**, **Mid**, **Treble**, **Presence**, **Master**, **Circuit Clip**, and **Tape Saturation**) and **Capture** to load neural amp captures in pure Rust (`.nam` JSON or `.namb` binary with CRC32 check, supporting **A2-Lite (3ch)** and **A2-Full (8ch)** WaveNet captures). In **Capture** mode you can step through captures in the folder with **◀ / ▶**, inspect the architecture and sample rate, and dial **Input** and **Level**; missing or unsupported capture files show an amber warning and fall back safely to the **Modeled** head. The **Cabinet** unit stays independent underneath, so you can pair either head mode with a **Modeled** cabinet (plus the **Mic** / **Mic Distance** XY pad and live readouts) or a **Custom IR** `.wav` impulse response loaded off the audio thread using Dōri's built-in partitioned FFT convolution engine. In **Custom IR** mode you can step through `.wav` files in the folder with **◀ / ▶**, inspect the vector frequency-response curve, and adjust **Level**, **Low Cut**, and **High Cut**. Both the capture path and IR path persist with the project; if a saved `.wav` file is missing or unreadable, Guitar Amp warns you and falls back safely to the **Modeled** cabinet.

**Circuit Clip** adds diode clipping, and **Tape Saturation** adds drive with a small amount of magnetic memory. Start with one stage at a time. Both are optional.

**Guitar Board** also includes two original `#![forbid(alloc)]` nonlinear processors appended at the end of the board (preserving existing saved pedal indices):

- **Slew Distortion:** Sample-rate-normalized per-sample slew-rate limiter with smoothed **Slew Limit**, **Drive**, 1-pole **Tone** low-pass, and **Mix** controls.
- **Half-Cycle Glitch:** Deterministic zero-crossing processor that randomly scales positive/negative half-cycles by **Multiplier** (`0.0` for dropouts, `0.5` for softening, `-1.0` for polarity flips) according to **Glitch Prob** (`0–100%`) and **Mix**.

### Mastering Assistant

Choose **Mix > Mastering Assistant** to open its insert on the master bus. Use **Analyze Mix** to measure the arrangement or, with Cycle on, just that range. To match another mix, use **Choose Reference…** before starting analysis. Audition the proposed EQ, dynamics, and level on Stereo Out before exporting. The assistant needs a free master insert slot the first time you open it. For long arrangements, select a shorter Cycle range to analyze.

When the mix is ready, [check the bounce and export WAV](file-browser-and-export.md#bounce-a-mix-to-wav).
