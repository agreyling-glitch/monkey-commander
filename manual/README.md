# Editing the Monkey Commander user guide

Open **Help → User guide** with Monkey Commander running. The guide runs offline in an Edge app window on Windows or in the default browser. Keep Monkey Commander open while reading and editing. After restarting the application, reopen the guide through Help.

## Editing a chapter

Use **A−** and **A+** in the toolbar to adjust chapter text from 14 to 24 px. **A** restores 17 px. The guide saves your preference and repaginates the binder and print view. The cover and contents keep their original lettering.

1. Use Contents or a colored tab to open a chapter. Click the arrow beside a chapter in Contents to jump to any heading or subheading. Choose **Edit chapter** to open its Markdown file. Windows uses Notepad. Linux checks `VISUAL`, then `EDITOR`, then the desktop file association.
2. Save the file as UTF-8. The visible guide checks for changes every two seconds and keeps your place in the chapter.
3. Use **Ctrl+F** to search, the arrow keys to turn pages, and Print to produce a paper copy or PDF.

A debug build in this checkout reads [chapters](chapters/) directly. Installed and portable builds copy the bundled chapters and images into your profile on first use. The default guide folder is `%APPDATA%\Monkey Commander\manual` on Windows and `~/.config/Monkey Commander/manual` on Linux.

After normalizing Windows line endings, the reader checks the filename and original SHA-256 digest against the lists for [0.14.0](0.14.0.sha256), [0.15.0](0.15.0.sha256), [0.16.0](0.16.0.sha256), [0.17.0](0.17.0.sha256), [0.18.0](0.18.0.sha256) and [0.18.1](0.18.1.sha256). Only unchanged copies update automatically. Personal edits and additional chapters stay in place. Back up that directory before changing machines. To get a new bundled copy of a chapter you edited, move the edited file outside the chapters directory and reopen the guide after restarting the app.

## Writing pages

- Wrap plain text in `==text==` for yellow highlighting. For coloured text, start with a circle as in `==🔴Important message==` or `==🔵Blue text==`. Keep the phrase on one line.
- Choose 🔴 red, 🟠 orange, 🟡 yellow, 🟢 green, 🔵 blue, 🟣 purple, 🟤 brown, ⚫ black or ⚪ white. The guide hides the leading circle on screen and in print. Yellow uses a dark gold and white has a fine outline for readability on cream paper.

- Add a UTF-8 file such as `11-reference.md` in the chapters directory. Names sort alphabetically. The first level-one heading supplies the contents entry.
- Use short paragraphs, headings, numbered lists, emphasis and tables. A horizontal rule on a separate line starts a fresh page. Pages flow automatically and each chapter starts on a new spread.
- Use a separate line for each step title and indent its continuation by three spaces. Keep titles short. Very long individual blocks may be split as plain text.
- Place PNG, JPEG or WebP files in the adjacent images directory. Use simple filenames and a relative path as shown below. Click an image to enlarge it.
- To link a chapter by filename prefix, use `[Hardware and firmware](#chapter-13)`. To go straight to a section, use its exact heading as the link text, as in `[Copy files between C64 Ultimates](#chapter-03)`. The reader and print view use the first matching heading or the chapter opening if none matches. They update page numbers when the text size changes.
- A chapter opening with room opposite a full-page illustration can show a short directory of automatically numbered topics.
- For a numbered screenshot, add an optional Markdown image title. Start with the original pixel width and the rectangle to show (left, top, width, height). Separate each numbered caption with a vertical bar. Give each caption an x and y position in the original screenshot, followed by a short description. Keep the positions clear of labels and buttons. For example, `![Tools](../images/tools.jpg "1402 186 49 394 452 | 418 106 Open Game Library. | 404 464 Change settings.")` shows a detail of a 1402-pixel-wide window. Click the picture to see the same labels at large size.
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

## Build the standalone HTML and PDF

From the repository root on Windows, run `node manual/export.cjs` with the project’s Rust dependencies cached, Playwright available to Node and Microsoft Edge installed. The exporter runs an explicit Cargo test to render the embedded stock chapters with the application’s Markdown rules. It never reads the editable user profile.

The exporter embeds the reader, its licence and the referenced pictures in one HTML file. It opens that file in headless Edge offline, checks the illustrations and internal links, and prints the default 17 px layout. It writes both editions to `output/pdf`, `release` and `website/downloads`. Review the PDFs and test Contents and Search in the HTML file before distribution.

Use `data-section` with the exact section heading before the PDF `href` on the homepage. Export updates the page count and these links from `target/guide/pages.json`. PDF viewers count the cover as page 1. The printed page number starts with the contents.

Before changing a bundled chapter, record the SHA-256 of the previous stock UTF-8 source with LF line endings in the version’s chapter hash list. This lets the app update known originals while preserving edited chapters. Give replacement pictures new filenames so existing reader folders receive them.

## Reader files

The application embeds the reader, starter content and StPageFlip at build time. Runtime Markdown edits require no compilation. Rebuild to distribute a new set of starting files. The reader serves these resources only on the local loopback interface through a per-process random path.

[StPageFlip](https://nodlik.github.io/StPageFlip/) 2.0.7 is vendored from the npm package `page-flip`, file `dist/js/page-flip.browser.js`. Its [MIT license](vendor/LICENSE) is included alongside the script and available in About → Credits. The package integrity is `sha512-96lQFUUz7r/LZzEUZJ3yBIMEKU9+m8HMFDzTvTdD6P7Ag/wXINjp9n0W7b4wanwnDbQETo4uNUoL3zMqpFxwGA==`.
