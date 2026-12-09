# Browse and import files in Dōri

Use the Media Browser to find a sample, hear it against your arrangement, and place it on a track. These steps use Dōri `0.1.0-alpha.15` or later. Open a project and have an audio file, such as a WAV drum hit, ready.

## Find a file

1. Choose **View > Show Media Browser**, then select **All Files**.
2. Use **Computer / Drives** or **Home** to reach your samples folder. **Current Project Folder** takes you to the folder containing the saved project. The breadcrumbs above the file list let you jump back to a parent folder.
3. Type part of the file name in **Search** to look in the current folder and its subfolders. For example, type `kick` and click **Show Search Conditions** (the plus beside the search box). Use **Add Condition** to make two **Extension** rules, one for `wav` and one for `flac`. Choose **any** so files with either extension appear, as long as their name or path contains `kick`.

Use **List View** to sort results by **Name**, **Path**, **Date**, or **Size**. To use **Miller Column View** for browsing folders side by side, clear the search text and remove active conditions. Hiding the conditions doesn't clear them.

To come back to a folder later, open **Browser Actions** (the three dots in the footer) and choose **Bookmark Current Folder**. Use **Bookmarks** in the navigation row to return to it. If files you just added aren't listed, choose **Browser Actions > Refresh**.

## Preview and place the file

1. Select the audio file and click **Play Preview** in the browser footer. Click or drag on the waveform to skip to a different point in the preview. Turn on **Auto-Preview** to hear audio files as you select them. You can preview while the arrangement plays; nothing is added to the project until you import it.
2. Drag the file into the timeline lane of an Audio track at the position you want. Drop it in an empty lane below the tracks to create a new track. To place it at the playhead instead, select the destination track and click **Import** in the footer or double-click the file. Dōri creates an Audio track if the selected track can't take audio.
3. Check that the new audio region starts where you expected, then save the project.

You can also drag a MIDI file onto an Instrument track. A file with multiple parts can create additional tracks. Dropping an SFZ file onto an Instrument track loads the instrument on that track; drop it below the tracks if you want to keep the existing instrument and create a new track.

When you select a project file, the footer says **Open** instead of **Import**. This opens the selected project rather than adding anything to the current one.

## Check which files the project uses

1. Switch from **All Files** to **Project**. The **Uses** column counts references in the project, and **Status** flags missing files and unused entries.
2. Click **Remove Unused Entries** to clear entries that are no longer referenced. This removes them from the project's list without deleting files from disk or removing regions. Save the project to keep the updated list.
