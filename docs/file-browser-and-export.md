# File Browser, projects, and audio export

[User guide home](README.md)

## Find and audition files

![Media Browser in Miller Column View with a selected WAV sample and its preview waveform in the footer](screenshots/media-browser.webp)

1. Choose **View > Show Media Browser**. Select **All Files** to browse folders or **Project** to see the files the current song uses.
2. In **All Files**, use **Computer / Drives**, **Home**, or **Current Project Folder** to get to a folder. **Current Project Folder** is available once the project has a location. Use the back and forward buttons or click a breadcrumb to move between folders.
3. In **List View**, double-click a folder to open it. Click **Name**, **Path**, **Date**, or **Size** to sort, or drag a column boundary to resize it. In **Miller Column View**, click a folder once to show its contents in the next column. Clear the search and remove active conditions before switching to columns.

To find kick samples anywhere under the current folder, type `kick` in **Search**. Click **Show Search Conditions**, the plus beside the search box. Use **Add Condition** to make two **Extension** rules, `wav` and `flac`, and choose **any**. The file still has to match `kick`; **any** means it can match either rule. Choose **all** when a file must match every rule. Other conditions include **Kind**, **Name**, **Path**, **Size**, and **Modified Date**. Hiding the rows leaves the conditions active.

Select a supported audio file and click **Play Preview** in the footer. Click or drag the little waveform to skip ahead or back. Turn on **Auto-Preview** to hear files as you select them, or use **Stop Preview** to hear the song by itself again. Preview can play over the arrangement. It starts independently of the beat, so check the timing on a track before committing to a loop.

The three-dot **Browser Actions** menu has **Refresh** for files you just copied in and **New Folder** to organize samples. **Show in System File Manager** reveals the selected item or opens the current folder when nothing is selected. Hidden files and common cache folders are skipped by default. Choose **Show Hidden & System Files** if that's where you keep a library.

## Import and place media

- To place audio at the start of the bar containing the playhead, select an Audio track, choose a file in the Media Browser, and click **Import** or double-click it. Dōri creates an Audio track if the selected track can't accept audio.
- To set the position with the pointer, drag a file into the timeline lane of a compatible track. Drop it in the empty timeline below the tracks to make a new track. MIDI works with compatible instrument tracks; an SFZ dropped on an Instrument track changes that track's instrument.
- When the selected item is a folder or project, the footer button says **Open**. Opening a project replaces the session in the workspace instead of adding tracks to it.

In **Project**, check **Uses** and **Status** before moving or archiving files. **Missing** means Dōri can't find the file; **Unused** means no part of the song refers to it. **Remove Unused Entries** clears unused entries from the list. It does not delete files on disk or remove anything still used by the song.

## Save User Loops and bookmarks

To reuse a beat or riff across songs:

1. Open **View > Show Library** and drag an audio or MIDI region from the timeline into the Library. Look for **Add to Loops Library** as you hover over it.
2. In **Add Region to Loops Library**, give it a name and pick **Loop** or **One-shot**. Add tags such as key or genre if they'll help you find it later, then click **Create**.
3. In **All Files**, open **User Loops** to find saved loops. Drag a loop into the arrangement to use it in a song. Keep the source audio accessible if a saved loop uses it.

To save a folder on disk, browse to it and choose **Browser Actions > Bookmark Current Folder**. Jump back from **Bookmarks**. Use **Browser Actions > Manage Bookmarks…** to change the order or remove a bookmark. Removing a bookmark leaves its folder and files in place.

## Open, save, and recover projects

- **File > Save** writes the current `.douri` project. Use **File > Save As…** to switch to a new copy, or **File > Save A Copy As…** to make a copy and keep working on the original. Keep copies of the source recordings and any libraries the song uses when you move it to another computer.
- In **All Files**, select a `.logicx` or `.band` project bundle and click **Open** to start a new Dōri project from it. To bring the material into the song you're already working on, choose **File > Import > Other Projects…** and select the bundle's folder. A `.logicx` import is a preview: read the import report and check tracks, plugins, and mix settings by ear. A `.band` import brings in audio files as tracks; it doesn't rebuild the original arrangement. Save the result as a new `.douri`.
- If Dōri offers an autosave copy at startup, read the project name and time and click **Recover**. Check the edits and recordings, then use **Save As…** if you want to keep your earlier save too. **Discard** deletes the recovery copy and its recordings. An autosave is a recovery point, not a replacement for saving as you work.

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

See [supported formats](shortcuts-and-formats.md#supported-formats) for other ways to bring material in or share it.
