# Using VST3 and CLAP plugins

[User guide home](README.md)

Use an instrument plugin to play MIDI notes and an effect plugin to process sound already on a channel. Install the plugin version made for your operating system and for a 64-bit host. Finish any setup or authorization the plugin requires before opening the project that uses it.

## Add a scan folder

![Plugin Manager with format and category filters, the plugin list, and Custom Paths](screenshots/plugin-manager.webp)

1. Choose **Window > Plugin Manager**. Dōri looks in the standard plugin folders. If your plugin is already listed, you don't need to add another path.
2. Open **Custom Paths** and click **Add Path…**. Choose the folder where your VST3 or CLAP plugins are installed, then wait for the scan. Use **Rescan Plugins** after installing or moving plugins.
3. Use **Search**, or narrow the list by **Category**, **Format**, or **Manufacturer**. Look under **Failed Plug-ins** if a plugin isn't available. After fixing or updating a plugin, use **Retry Failed Plug-ins**.

The checkbox at the left of each row controls **Show in plug-in menus**. Clear it to hide a plugin from the picker without uninstalling it or removing existing instances from your songs. Check it again to show the plugin. A plugin that a project uses but Dōri cannot find appears under **In Use** as **Not found**; install the matching plugin before judging or exporting that mix.

## Load an instrument or effect

| To load… | Where to click |
| --- | --- |
| A synth or sampler | Select a Software Instrument track and open the track **Inspector**. Use the instrument slot's menu and select the plugin under **VST3 Instruments** or **CLAP Instruments**. Then play in a new part or use an existing MIDI region to hear it. |
| An audio effect | Open the Mixer and click an empty **Audio FX** slot. In the Plugin Picker, search for the plugin by name and choose the result with the format you installed. |

To replace an effect, open the filled slot's menu using its arrow at the right. To hear the track without that effect while keeping its settings, use the slot's power button or **Bypass**.

## Open and use a plugin window

1. Click the middle of a filled instrument or effect slot in the Mixer. If the plugin supplies its own editor and it can open on your desktop, Dōri opens it.
2. If the plugin opens with Dōri's own controls instead, use those controls to change the available parameters. Click **Editor** when that button is available to switch to the plugin's window. Some plugins have no separate editor.
3. Close the window when you're done. The plugin stays on the channel. Save the project after you dial in the sound.

If a preset or sample-based instrument depends on a library outside the project, keep that library available when you move the song. [Bounce a track to WAV](file-browser-and-export.md#export-tracks-and-stems) when the recipient may not have the same instrument or effect.
