# Framelark user guide

Cut it. Caption it. Keep it yours.

Framelark edits videos and makes memes on your own computer. It never uses the internet: no account, no upload, no tracking. Your original video is never changed. Every result is saved as a new file in a place you choose.

![The home screen](images/home.png)

## Getting started

1. Open Framelark and pick what you want to make, or drop a video onto the window.
2. Choose a video. Framelark shows its length, picture size and sound.
3. Make your changes. You can undo and redo everything.
4. Press **Save as new file…**, choose a name and a folder, and wait for the progress bar to finish.

Framelark opens MP4, MOV, MKV, AVI, WebM, M4V and GIF files.

## Make a meme

![Making a meme](images/meme-editor.png)

- Press **Add meme caption (top and bottom)** for the classic white text with a black outline. Click the text in the list to change it.
- **Add text** adds a caption you can style: font, size, colour, outline, shadow, see-through and turn.
- **Stickers** and **Add a picture** put an image on the video. PNG pictures keep their see-through parts, and animated GIF stickers move.
- Drag anything on the video to move it, or select it and use the arrow keys. Hold Shift for bigger steps.
- **Appears at** and **Disappears at** set when each item is on screen.
- The **Layers** list sets what is in front. The top of the list is in front.
- Press Delete to remove the selected item.

What you see in the preview is what you get in the saved file. The captions are drawn the same way in both.

## Trim

Play the video and press **Start here** and **End here**, or type the times. **Use the whole video** clears the trim.

## Cut or split

![Cutting into parts](images/split.png)

- **Cut at the playhead** adds a cut where the video is paused. Each cut makes one more part.
- **Split into equal parts** cuts the video into 2 or more parts of the same length.
- **Exact cuts** land on the exact frame. They re-save the video, so they take longer.
- **Fast cuts** do not change the quality and are very quick, but each cut moves to the nearest keyframe, so it can be up to a second off.
- Choose a folder and a name. The parts are saved as "name part 1", "name part 2" and so on.

## Join clips

![Joining clips](images/join.png)

- Add two or more videos and drag them, or use **Move up** and **Move down**, to set the order.
- When the clips have different shapes, choose **Add black bars** to show everything, or **Fill the frame** to cut the edges.
- The joined video takes the size of the first clip unless you choose another size.
- Clips that already match are joined without re-saving, so there is no quality change.

## Speed up or slow down

- Choose a speed from 0.5x (half speed) to 2x (double speed), in steps of 0.1.
- Apply it to the **Whole clip** or **Only part of it**.
- **Keep voices sounding normal** is on by default. Turn it off for the chipmunk or slow-motion voice effect.
- The new length is shown before you save.

## Make it bigger (upscale)

![Upscaling](images/upscale.png)

- Choose 720p, 1080p, 4K, 5K or 8K. Only sizes bigger than your video are offered.
- **Fast** enlarges smoothly and quickly.
- **AI** uses a built-in AI model to make edges sharper. It is much slower and works best with a graphics card. If your computer cannot run it, Framelark tells you and uses Fast instead.
- **Show before and after** shows a close-up of one frame both ways.
- 5K and 8K files are very large and slow to make. Make sure you have several GB of free disk space.

## Change format

Save as MP4, MOV, MKV, WebM or GIF. If the new format can hold the same video, choose **Original (keep quality)** and nothing is re-saved.

## Saving

- **Quality**: Original keeps the quality when possible, High looks the same as the original, and Small makes a smaller file with some quality loss.
- Framelark always tells you which one will happen, in plain words: "No re-encoding: identical quality", "Re-encoded at high quality: visually the same" or "Re-encoded smaller: some quality loss".
- The size estimate shows about how big the file will be.
- **Remove location and device info** is on by default. It removes where and on what the video was filmed.
- **Advanced** lets you choose the encoder and a bitrate. You never need it.
- Press **Cancel** at any time. A cancelled job leaves no half-finished file behind.

## Undo, projects and recovery

- Undo with Ctrl+Z (Cmd+Z on Mac). Redo with Ctrl+Shift+Z or Ctrl+Y (Cmd+Shift+Z on Mac).
- **Save project** keeps your edits in a small file so you can carry on later with **Open a saved project**.
- Framelark saves your work as you go. If it closes unexpectedly, it offers to restore your work the next time you open it.

## Troubleshooting

- **"This kind of file is not supported"** or **"damaged"**: the file may be broken or use an unusual codec. Try another copy of the video.
- **Not enough disk space**: free some space or choose another folder, then try again.
- **The preview looks softer than the video**: some formats are previewed from a quick copy. The saved file always uses full quality.
- **AI mode is not offered**: your graphics card does not support Vulkan or Metal. Fast mode still works.
- **A big upscale is slow**: AI upscaling of long or 4K+ videos can take hours. Try a short clip first.

## Privacy

Framelark has no network code paths. It does not check for updates, send crash reports or download fonts. Logs stay on your computer and never contain your file names. You can clear them with **Clear local logs** in About.
