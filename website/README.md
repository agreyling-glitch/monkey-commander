# Monkey Commander website

The static site is prepared for `https://commander.monkeytactics.com/`. It works without a framework or external assets.

The homepage uses `home.css` with the pixel landscape in `assets/sunset.png` and the transparent foreground in `assets/sunset-desk.png`. Keep the full workspace tour and guide article IDs stable so saved links continue to open the correct topic. The social preview uses `assets/c64-studio.png`.

The download preparation script also fills in the size and SHA-256 digest on each package card. After preparing downloads, run `./website/publish-cloudflare.ps1 -StageOnly` to validate the public files, sizes, hashes and version locally. It returns a staging directory without contacting Cloudflare.

While Wrangler is running locally, use `node website/test-home.cjs` with Playwright and Microsoft Edge to check the tours, screenshot viewer, guide, mobile navigation, legacy links and both Windows downloads. Install 7-Zip on the Windows build machine if the default portable x64 ZIP exceeds 25 MiB. The release script can then fit more data into an Explorer-compatible ZIP using Deflate.

The Changelog page is generated from the repository’s CHANGELOG.md during publishing. For a local preview, run `./website/build-changelog.ps1` with PowerShell 7 and open `website/changelog.html`. Edit the Markdown to update both the website and the in-app page.

For a live local preview, run the following from the repository root in PowerShell 7 with Wrangler installed. Open `http://127.0.0.1:8787/` and leave the terminal running. Stop any previous preview on that port first. The local compatibility date matches the installed development runtime. Production uses `website/wrangler.jsonc`.

```powershell
./website/build-changelog.ps1
wrangler dev --local --name monkey-commander --assets ./website --ip 127.0.0.1 --port 8787 --compatibility-date 2026-07-29 --live-reload
```

For a documentation refresh, follow the [manual export instructions](../manual/README.md#build-the-standalone-html-and-pdf). Run `node manual/export.cjs` from the repository root. It updates the offline HTML and PDF downloads, the PDF page count and the homepage links marked with `data-section`. Use `./website/build-changelog.ps1` for the local release notes. Neither command publishes the site or changes the application packages.

When preparing a Windows release, run `./website/prepare-download.ps1` in PowerShell after building the packages and both guides. It copies both editions, verifies and copies the versioned MSI and ZIP, writes their public SHA-256 files and generates the version manifest used by the download page and older versions of Monkey Commander. The generated downloads are excluded from Git. Add any new public screenshots to the explicit list in `publish-cloudflare.ps1`.

From the repository root, use `./website/publish-cloudflare.ps1 -DryRun` to check the package and `./website/publish-cloudflare.ps1` to publish it with an authenticated Wrangler CLI. The script verifies both downloads and stages the public files. The Worker serves them at `commander.monkeytactics.com` through a Cloudflare-managed custom domain. Windows builds and site uploads run locally.

When releasing, update the visible version and JSON-LD `softwareVersion` in `index.html` to match the download manifest. The publish script checks both. Keep `sitemap.xml`, canonical URLs and social links in sync when adding pages. Use the public extensionless URLs there. Local HTML navigation retains file extensions until staging.

When updating the app’s license or attribution files, update the corresponding text on the notices page.

The shared MonkeyTactics footer uses local copies of the main site’s `assets/css/shared/site-footer.css` and `favicon.svg` (here `site-footer.css` and `assets/monkeytactics.svg`). Keep the static footer in `index.html`, `changelog.template.html` and `third-party-notices.html` in sync. Main-site links use absolute URLs. The Monkey Commander application link returns to the local homepage. App-specific notices, guide and checksums stay in the resources row above the shared footer.

<details>
<summary>Social preview artwork production notes</summary>

`assets/c64-studio.png` was generated with the built-in image-generation tool. The project mascot is the app’s own artwork.

Landscape 3:2 editorial pixel-art illustration for a dark retro-computing software website. Draw a single complete Commodore 64 breadbin keyboard computer on a desk in front of a chunky vintage CRT monitor, a single 5.25 inch floppy disk lying on the near right of the desk. Three-quarter view from slightly above on the left. CRT displays an original pixel-art mountain landscape in amber orange with deep near-black indigo shadows, a setting orange sun and tiny sparse stars. An exacting 1990s pixel artist's hand-dithered shading with visible square pixels, beautifully detailed rows of dark keys, recognizably shaped warm cream-gray hardware with amber rim lighting, sparse muted lavender shadow edges. Large confident central silhouette; monitor stacked behind the keyboard, both completely within image with generous breathing room. Near-black charcoal #151619 background, object's shadows dissolve into background at edges; subtle dark pixel grid on the ground. Square pixel dithering, very restrained palette, no writing, no labels, no logos, no titles, no badges, no ribbons, no people. A polished collectible computer-game manual illustration rather than a 3D rendering.

</details>
