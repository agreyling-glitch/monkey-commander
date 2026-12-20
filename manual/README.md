# Editing the Monkey Commander user guide

Open **Help → User guide** with Monkey Commander running. The guide runs offline in an Edge app window on Windows or in the default browser. Keep Monkey Commander open while reading and editing. After restarting the application, reopen the guide through Help.

## Editing a chapter

Use **A−** and **A+** in the toolbar to adjust chapter text from 14 to 24 px. **A** restores 17 px. The guide saves your preference and repaginates the binder and print view. The cover and contents keep their original lettering.

1. Use Contents or a colored tab to open a chapter. Choose **Edit chapter** to open its Markdown file in Notepad on Windows.
2. Save the file as UTF-8. The visible guide checks for changes every two seconds and keeps your place in the chapter.
3. Use **Ctrl+F** to search, the arrow keys to turn pages, and Print to produce a paper copy or PDF.

A debug build in this checkout reads [chapters](chapters/) directly. Installed and portable builds seed `%APPDATA%\Monkey Commander\manual\` with the bundled chapters and images on first use. Existing files are kept when new starter files are added. Back up that directory before changing machines. To restore an original, move your edited file outside the chapters directory and reopen the guide after restarting the app.

## Writing pages

- Wrap plain text in `==text==` for yellow highlighting. For coloured text, start with a circle as in `==🔴Important message==` or `==🔵Blue text==`. Keep the phrase on one line.
- Choose 🔴 red, 🟠 orange, 🟡 yellow, 🟢 green, 🔵 blue, 🟣 purple, 🟤 brown, ⚫ black or ⚪ white. The guide hides the leading circle on screen and in print. Yellow uses a dark gold and white has a fine outline for readability on cream paper.

- Add a UTF-8 file such as `10-reference.md` in the chapters directory. Names sort alphabetically. The first level-one heading supplies the contents entry.
- Use short paragraphs, headings, numbered lists, emphasis and tables. A horizontal rule on a separate line starts a fresh page. Pages flow automatically and each chapter starts on a new spread.
- Use a separate line for each step title and indent its continuation by three spaces. Keep titles short. Very long individual blocks may be split as plain text.
- Place PNG, JPEG or WebP files in the adjacent images directory. Use simple filenames and a relative path as shown below. Click an image to enlarge it.
- Raw HTML is displayed as text. Remote images are disabled. External HTTPS links open separately.

```markdown
# Live View

![Live View window](../images/live-view.png)

---

## Starting a session

1. **Connect your Ultimate**
   Press Ctrl+K and choose the device.

> [!TIP]
> Press F11 for full screen.
```

## Reader files

The application embeds the reader, starter content and StPageFlip at build time. Runtime Markdown edits require no compilation. Rebuild to distribute a new set of starting files. The reader serves these resources only on the local loopback interface through a per-process random path.

[StPageFlip](https://nodlik.github.io/StPageFlip/) 2.0.7 is vendored from the npm package `page-flip`, file `dist/js/page-flip.browser.js`. Its [MIT license](vendor/LICENSE) is included alongside the script and available in About → Credits. The package integrity is `sha512-96lQFUUz7r/LZzEUZJ3yBIMEKU9+m8HMFDzTvTdD6P7Ag/wXINjp9n0W7b4wanwnDbQETo4uNUoL3zMqpFxwGA==`.
