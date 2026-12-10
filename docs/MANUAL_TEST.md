# Manual test checklist

Run this on a real Mac and a real Windows PC before each release, using the built installers, not a development build. Tick each line and note the OS version and hardware. Anything that fails blocks the release.

Test media to have ready:
- a phone video filmed in portrait (rotated, variable frame rate)
- a 4K clip
- an HDR clip if you have one
- a clip with no sound
- an MKV, an AVI, a WebM and a GIF
- a file over 4 GB
- a file with emoji and accents in its name
- a corrupt file (cut a video in half with any tool)

## Install and first run

- [ ] The installer size is close to `DECISIONS.md` D12, and the checksum matches `SHA256SUMS.txt`.
- [ ] The first-run steps in `RELEASE.md` work exactly as written. You never need to turn off Gatekeeper or SmartScreen.
- [ ] The app opens offline with Wi-Fi off. Nothing asks for network access, and the macOS firewall or Little Snitch/LuLu shows no connection attempts during this whole checklist.
- [ ] The icon, name "Framelark by Thani", tagline and colours are correct in the Dock or taskbar, the window title and About.

## Every feature (F1–F10)

- [ ] **F1**: open each test file. The info card is right, rotated video stands up, and the corrupt file gives a clear message.
- [ ] **F2**: convert MP4 to MKV with Original. The statement says "No re-encoding" and it saves in seconds. Convert to WebM and GIF.
- [ ] **F3**: upscale 480p to 1080p in Fast and in AI. The before and after preview shows the difference. A 4K source offers only 5K and 8K.
- [ ] **F3 AI**: on a machine with a GPU, AI mode completes on a 10-second clip. On a machine without Vulkan or Metal, the app says so and uses Fast.
- [ ] **F4**: join a portrait and a landscape clip with Add black bars, then with Fill the frame. Join 50 short clips.
- [ ] **F5**: split with exact cuts and with fast cuts. Play every part. Trim with Start here and End here.
- [ ] **F6**: 0.5x and 2x with voices kept normal, and with the chipmunk effect. Speed on only part of the clip. Lips stay in sync to the end.
- [ ] **F7**: make a meme with the top and bottom preset, an emoji caption, a PNG sticker, an animated GIF sticker and a rotated, see-through text. Layer order and timing match the preview.
- [ ] **F8**: the preview plays every format, and the preview-copy notice appears only where expected.
- [ ] **F9**: the size estimate is within about 30% of the real size. Location and device info are gone from the saved file (check with exiftool or the file's info panel).
- [ ] **F10**: undo and redo 20 steps. Force-quit the app (Activity Monitor or Task Manager) mid-edit, reopen, and choose Restore my work. The original file is unchanged (compare checksums before and after).

## Hardware and fallbacks

- [ ] The hardware encoder is used where available (faster than software). Advanced, then Software only, still works.
- [ ] Windows without an NVIDIA card: MP4 export works through Media Foundation.
- [ ] Mac: MP4 export works on both Apple Silicon and Intel builds.
- [ ] 8K MP4 on a machine whose H.264 encoder cannot go that large gives HEVC, or the clear "choose MKV or WebM" message, and MKV works through VP9.

## Faults

- [ ] Cancel a long upscale. It stops within 2 seconds and leaves no file.
- [ ] Fill the disk (or pick a nearly full USB stick). You get a clear message and no partial file.
- [ ] Unplug the USB stick holding the source mid-export. You get a clear message and the app stays usable.
- [ ] Try to save over the source file. It is refused.

## Accessibility

- [ ] Do a full meme journey with the keyboard only. Focus is always visible.
- [ ] VoiceOver (Mac) and Narrator (Windows) read every button, slider and progress update.
- [ ] Do the same at 200% system text size or display scaling. Nothing is cut off.
- [ ] The light, dark and "Match my computer" themes all work.

## Security spot checks

- [ ] Right-click does nothing in the release build. There is no way to open developer tools.
- [ ] Open a project file edited to point at `/etc/passwd` or `C:\Windows\win.ini`. It is not opened or granted.
- [ ] A file named `$(touch PWNED).mp4` exports normally, and no PWNED file appears.
