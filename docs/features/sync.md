# Sync between devices

A vault is a folder of plain files, so any service that syncs folders syncs a vault. Olivine has no sync service of its
own: put the vault into the folder of iCloud Drive or Google Drive, and the service carries the changes. Olivine watches
the folder and shows what comes in while it is open.

Use **one** service for a vault. Two services on the same folder make conflicts.

## iCloud Drive

For macOS. Obsidian warns that iCloud Drive on Windows can duplicate or damage files; the same holds for a vault of
Olivine, because the service moves the files.

1. Turn on iCloud Drive in System Settings.
2. In Finder, make a folder for the vault in iCloud Drive, or move the folder of your vault there while it is closed in
   Olivine.
3. In Olivine choose "Open folder as vault" and pick that folder.
4. In Finder, right-click the folder and choose "Keep Downloaded" (macOS 15 and later). On older systems turn off
   "Optimize Mac Storage" in the iCloud settings.
5. On the other Mac wait until the folder has arrived, then open it the same way.

## Google Drive

For macOS and Windows, with Google Drive for desktop.

1. Install Google Drive for desktop and sign in.
2. Make a folder for the vault in Google Drive, or move the folder of your vault there while it is closed in Olivine.
3. In Olivine choose "Open folder as vault" and pick that folder.
4. Make the folder available offline, or let Google Drive mirror your files instead of streaming them.
5. On the other computer wait until the folder has arrived, then open it the same way.

## Why the files must be on the computer

Olivine reads every note for the links, the graph and the search. A file that the service keeps only online is slow to
open or missing.

## When two devices change the same note

- The service decides which version it keeps under the name, and may put the other one beside it as a second file. It
  shows up in the file tree as a note of its own: compare the two and delete one.
- A note that changes on disk while you have unsaved text in it keeps your text. The other version is put into the file
  recovery first, and the status bar says so.
- Let the service finish before you go on at the other device. Sync is no backup: a deletion is synced too.

## Settings

The folder `.olivin/` in the vault is synced with it: settings of the vault, bookmarks, and also the layout of the
window (`workspace.json`), so the device that was used last decides how the window opens on the next one.

## Git

Olivine can also sync a vault with a Git repository: "Git: Initialize repository" and "Git: Commit and sync" in the
command palette.
