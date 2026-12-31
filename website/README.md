# Monkey Commander website

The static site is prepared for `https://commander.monkeytactics.com/`. It works without a framework or external assets.

The homepage uses `home.css` with the pixel landscape in `assets/sunset.png` and the transparent foreground in `assets/sunset-desk.png`. Keep the full workspace tour and guide article IDs stable so saved links continue to open the correct topic. The social preview uses `assets/c64-studio.png`.

## Package hosting

Cloudflare R2 serves packages and SHA-256 files from the dedicated public bucket `monkeytactics-downloads`. Its custom domain is `downloads.monkeytactics.com` with minimum TLS 1.2 and the development URL disabled. Only public releases belong here. Keep feedback data, signing material and test builds out of the bucket.

Each release gets its own prefix, for example `monkey-commander/v0.18.0/monkey-commander-linux-x86_64.tar.gz`. The website Worker redirects the stable paths under `/downloads/` to those objects with HTTP 302. The Worker still serves the guides and `/downloads/version.json` for the web update checker. The 25 MiB per-file limit applies to Worker assets. Windows in-app updates still need the versioned MSI files and checksums on GitHub Releases.

## Prepare and preview

Build both guides and the release packages first. From 0.18.0 onward, place these files in `release/` with a matching `.sha256` file for each. Each checksum line contains the SHA-256 digest, two spaces and the exact versioned filename. Substitute the version from `Cargo.toml` for later releases.

- `monkey-commander-v0.18.0-windows-x64.msi`
- `monkey-commander-v0.18.0-windows-x64.zip`
- `monkey-commander-v0.18.0-linux-x86_64.tar.gz`

Run `./website/prepare-download.ps1` in PowerShell 7. It verifies the final packages, writes the stable filenames and checksums under the ignored `website/downloads/` directory, updates the homepage package details and generates the version manifest. It enables the Linux download and installation instructions starting with 0.18.0. Review the homepage release highlights and guide references separately.

The Changelog page is generated from the repository’s CHANGELOG.md during publishing. For a local preview, run `./website/build-changelog.ps1` with PowerShell 7 and open `website/changelog.html`. Edit the Markdown to update both the website and the in-app page.

For a local preview, stage a snapshot with Wrangler installed and open `http://127.0.0.1:8787/`. Re-stage after edits. Staging checks the versions, sizes, links and hashes without contacting Cloudflare.

```powershell
$stage = ./website/publish-cloudflare.ps1 -StageOnly
wrangler dev --local --name monkey-commander --assets $stage --ip 127.0.0.1 --port 8787 --compatibility-date 2026-07-29
```

Run `node website/test-home.cjs` with Playwright and Edge against that preview. The test checks the redirects and substitutes the local package bytes so it can verify unpublished releases. Manually clicking the download links follows the redirects to public R2. Run `./website/test-release.ps1` to rehearse staging with synthetic packages, including a 26 MiB Linux archive, without a build or network access.

For a documentation refresh, follow the [manual export instructions](../manual/README.md#build-the-standalone-html-and-pdf). Run `node manual/export.cjs` from the repository root. It updates the offline HTML and PDF downloads, the PDF page count and the homepage links marked with `data-section`. Use `./website/build-changelog.ps1` for the local release notes. Neither command publishes the site or changes the application packages.

## Publish

Use an authenticated Wrangler CLI. Run one publisher at a time. Keep older prefixes intact and issue a new version for changed packages. The script checks the origin for conflicting files before uploading, reuses identical objects and verifies every file via the public HTTPS domain before deploying the Worker.

- `./website/publish-cloudflare.ps1 -DryRun` checks the staged Worker with Wrangler and uploads nothing.
- `./website/publish-cloudflare.ps1 -DownloadsOnly` publishes the packages and checksums publicly, leaving the live website and its version manifest unchanged.
- `./website/publish-cloudflare.ps1` publishes the downloads, then deploys the site. If verification fails, the previous Worker stays live. Verify the failure before retrying. Reverting the Worker to the previous deployment restores its links and version manifest.

After deployment, run `node website/test-home.cjs --public` with Playwright and Edge. This runs the same desktop and mobile checks against the public site. It follows the verified redirects and checks the packages and checksums from R2 against the homepage.

Add new screenshots to the explicit list in `publish-cloudflare.ps1`. Keep `sitemap.xml`, canonical URLs and social links in sync when adding pages. Use the public extensionless URLs there. Local HTML navigation retains file extensions until staging.

When updating the app’s license or attribution files, update the corresponding text on the notices page.

The shared MonkeyTactics footer uses local copies of the main site’s `assets/css/shared/site-footer.css` and `favicon.svg` (here `site-footer.css` and `assets/monkeytactics.svg`). Keep the static footer in `index.html`, `changelog.template.html`, `privacy.html` and `third-party-notices.html` in sync. Main-site links use absolute URLs. The Monkey Commander application link returns to the local homepage. Both the shield and Legal privacy links point to `privacy.html`, published at `/privacy`. App-specific notices, guide and checksums stay in the resources row above the shared footer.

When data storage, network requests or website services change, review the [privacy audit](../docs/privacy-audit.md) and update the policy, including its visible date and `dateModified` metadata.

<details>
<summary>Social preview artwork production notes</summary>

`assets/c64-studio.png` was generated with the built-in image-generation tool. The project mascot is the app’s own artwork.

Landscape 3:2 editorial pixel-art illustration for a dark retro-computing software website. Draw a single complete Commodore 64 breadbin keyboard computer on a desk in front of a chunky vintage CRT monitor, a single 5.25 inch floppy disk lying on the near right of the desk. Three-quarter view from slightly above on the left. CRT displays an original pixel-art mountain landscape in amber orange with deep near-black indigo shadows, a setting orange sun and tiny sparse stars. An exacting 1990s pixel artist's hand-dithered shading with visible square pixels, beautifully detailed rows of dark keys, recognizably shaped warm cream-gray hardware with amber rim lighting, sparse muted lavender shadow edges. Large confident central silhouette; monitor stacked behind the keyboard, both completely within image with generous breathing room. Near-black charcoal #151619 background, object's shadows dissolve into background at edges; subtle dark pixel grid on the ground. Square pixel dithering, very restrained palette, no writing, no labels, no logos, no titles, no badges, no ribbons, no people. A polished collectible computer-game manual illustration rather than a 3D rendering.

</details>
