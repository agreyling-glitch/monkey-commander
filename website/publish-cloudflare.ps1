[CmdletBinding()]
param([switch]$DryRun, [switch]$StageOnly)

$ErrorActionPreference = 'Stop'
$downloads = 'downloads/monkey-commander-windows-x64.zip', 'downloads/monkey-commander-windows-x64.msi'
$publicFiles = @(
    'index.html', 'third-party-notices.html', 'styles.css', 'site-footer.css', 'tour.js',
    'home.css', 'assets/sunset.png', 'assets/sunset-desk.png', 'assets/monkeytactics.svg',
    'assets/monkey-commander.svg', 'assets/c64-studio.png', 'assets/dual-pane-workspace.jpg',
    'assets/game-library.png', 'assets/live-screen.png', 'assets/sid-studio.png', 'assets/assembly64.png', 'assets/interactive-menu.png',
    'assets/two-ultimates.jpg', 'assets/copy-to-ultimate.jpg', 'assets/c64u-services.png',
    'assets/lynx-preview.jpg', 'assets/disk-editor.jpg', 'assets/sid-queue.jpg',
    'assets/backup-summary.jpg', 'assets/restore-check.jpg', 'assets/disk-search.jpg', 'assets/koala-viewer.jpg',
    'downloads/Monkey-Commander-User-Guide.html', 'downloads/Monkey-Commander-User-Guide.pdf',
    'downloads/version.json', 'robots.txt', 'sitemap.xml', '_headers'
) + @($downloads | ForEach-Object { $_; "$_.sha256" })

# A fresh directory keeps deployment scripts, Git data, and older files off the site.
$target = Join-Path $PSScriptRoot '../target/cloudflare'
$stage = Join-Path $target ([guid]::NewGuid().ToString('N'))
foreach ($file in $publicFiles) {
    if ((Get-Item -LiteralPath (Join-Path $PSScriptRoot $file)).Length -gt 25MB) {
        throw "File exceeds the 25 MiB limit for a static asset: $file"
    }
    $destination = Join-Path $stage $file
    New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $destination
}

& (Join-Path $PSScriptRoot 'build-changelog.ps1') -Destination (Join-Path $stage 'changelog.html')

# Keep .html links usable in file previews. Publish the direct Cloudflare routes.
foreach ($page in 'index.html', 'changelog.html', 'third-party-notices.html') {
    $file = Join-Path $stage $page
    $html = [IO.File]::ReadAllText($file)
    $html = $html.Replace('href="index.html', 'href="/').Replace('href="changelog.html', 'href="/changelog').Replace('href="third-party-notices.html', 'href="/third-party-notices')
    [IO.File]::WriteAllText($file, $html)
}

$homeHtml = [IO.File]::ReadAllText((Join-Path $stage 'index.html'))
$version = (Get-Content (Join-Path $stage 'downloads/version.json') -Raw | ConvertFrom-Json).version
$schema = [regex]::Match($homeHtml, '(?s)<script type="application/ld\+json">(.*?)</script>').Groups[1].Value | ConvertFrom-Json
$app = $schema.'@graph' | Where-Object { $_.'@type' -eq 'SoftwareApplication' }
if (!$version -or $app.softwareVersion -ne $version -or !$homeHtml.Contains("Version $version <")) {
    throw 'Check the homepage version, SoftwareApplication metadata and downloads/version.json before publishing.'
}

foreach ($download in $downloads) {
    $archive = Join-Path $stage $download
    $expected = ((Get-Content -LiteralPath "$archive.sha256" -Raw).Trim() -split '\s+')[0]
    $ext = [IO.Path]::GetExtension($archive).TrimStart('.')
    $size = ((Get-Item -LiteralPath $archive).Length / 1MB).ToString('0.0', [cultureinfo]::InvariantCulture)
    if (!( $homeHtml.Contains("<span data-size=`"$ext`">$size MiB</span>") -and
           $homeHtml.Contains("<span data-digest=`"$ext`">$expected</span>") )) {
        throw "Stale package details for $download. Run website/prepare-download.ps1 before publishing."
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
        throw "Checksum mismatch for $download. Run website/prepare-download.ps1 before publishing."
    }
}

if ($StageOnly) {
    (Resolve-Path $stage).Path
    return
}
$options = @('deploy', '--config', (Join-Path $PSScriptRoot 'wrangler.jsonc'), '--assets', (Resolve-Path $stage).Path)
if ($DryRun) { $options += '--dry-run' }
& wrangler @options
if ($LASTEXITCODE -ne 0) { throw "Cloudflare deployment failed with exit code $LASTEXITCODE." }
