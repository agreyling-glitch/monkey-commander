# Monkey Commander website

The static site is prepared for `https://commander.monkeytactics.com/`. It works without a framework or external assets.

The Changelog page is generated from the repository’s CHANGELOG.md during publishing. For a local preview, run `./website/build-changelog.ps1` with PowerShell 7 and open `website/changelog.html`. Edit the Markdown to update both the website and the in-app page.

After a local x64 release build, run `./website/prepare-download.ps1` in PowerShell. It verifies and copies the versioned MSI and ZIP, writes their public SHA-256 files and generates the version manifest used by the download page and older versions of Monkey Commander. The generated downloads are excluded from Git.

From the repository root, use `./website/publish-cloudflare.ps1 -DryRun` to check the package and `./website/publish-cloudflare.ps1` to publish it with an authenticated Wrangler CLI. The script verifies both downloads and stages the public files. The Worker serves them at `commander.monkeytactics.com` through a Cloudflare-managed custom domain. Windows builds and site uploads run locally.

When updating the app’s license or attribution files, update the corresponding text on the notices page.

<details>
<summary>Hero artwork production notes</summary>

`assets/c64-studio.png` was generated with the built-in image-generation tool. The project mascot is the app’s own artwork.

Landscape 3:2 editorial pixel-art illustration for a dark retro-computing software website. Draw a single complete Commodore 64 breadbin keyboard computer on a desk in front of a chunky vintage CRT monitor, a single 5.25 inch floppy disk lying on the near right of the desk. Three-quarter view from slightly above on the left. CRT displays an original pixel-art mountain landscape in amber orange with deep near-black indigo shadows, a setting orange sun and tiny sparse stars. An exacting 1990s pixel artist's hand-dithered shading with visible square pixels, beautifully detailed rows of dark keys, recognizably shaped warm cream-gray hardware with amber rim lighting, sparse muted lavender shadow edges. Large confident central silhouette; monitor stacked behind the keyboard, both completely within image with generous breathing room. Near-black charcoal #151619 background, object's shadows dissolve into background at edges; subtle dark pixel grid on the ground. Square pixel dithering, very restrained palette, no writing, no labels, no logos, no titles, no badges, no ribbons, no people. A polished collectible computer-game manual illustration rather than a 3D rendering.

</details>
