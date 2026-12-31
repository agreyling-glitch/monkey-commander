#Requires -Version 7.0
[CmdletBinding(DefaultParameterSetName='Publish')]
param(
    [Parameter(ParameterSetName='DryRun')][switch]$DryRun,
    [Parameter(ParameterSetName='StageOnly')][switch]$StageOnly,
    [Parameter(ParameterSetName='DownloadsOnly')][switch]$DownloadsOnly
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-downloads.ps1')
$pages = 'index.html', 'third-party-notices.html', 'privacy.html'
$publicFiles = $pages + @(
    'styles.css', 'site-footer.css', 'tour.js',
    'home.css', 'assets/sunset.png', 'assets/sunset-desk.png', 'assets/monkeytactics.svg',
    'assets/monkey-commander.svg', 'assets/c64-studio.png', 'assets/dual-pane-workspace.jpg',
    'assets/game-library.png', 'assets/live-screen.png', 'assets/sid-studio.png', 'assets/assembly64.png', 'assets/interactive-menu.png',
    'assets/two-ultimates.jpg', 'assets/copy-to-ultimate.jpg', 'assets/c64u-services.png',
    'assets/lynx-preview.jpg', 'assets/disk-editor.jpg', 'assets/sid-queue.jpg',
    'assets/backup-summary.jpg', 'assets/restore-check.jpg', 'assets/disk-search.jpg', 'assets/koala-viewer.jpg',
    'downloads/Monkey-Commander-User-Guide.html', 'downloads/Monkey-Commander-User-Guide.pdf',
    'downloads/version.json', 'robots.txt', 'sitemap.xml', '_headers'
)

# A fresh directory keeps deployment scripts, Git data, and older files off the site.
$target = Join-Path $PSScriptRoot '../target/cloudflare'
$build = Join-Path $target ([guid]::NewGuid().ToString('N'))
$stage = Join-Path $build 'site'
foreach ($file in $publicFiles) {
    if ((Get-Item -LiteralPath (Join-Path $PSScriptRoot $file)).Length -gt 25MB) {
        throw "File exceeds the 25 MiB limit for a static asset: $file"
    }
    $destination = Join-Path $stage $file
    New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $destination
}

& (Join-Path $PSScriptRoot 'build-changelog.ps1') -Destination (Join-Path $stage 'changelog.html')

$version = (Get-Content (Join-Path $stage 'downloads/version.json') -Raw | ConvertFrom-Json).version
$packages = Get-ReleasePackages $version
# Keep .html links usable in file previews. Publish the direct Cloudflare routes.
$pages += 'changelog.html'
foreach ($page in $pages) {
    $file = Join-Path $stage $page
    $html = [IO.File]::ReadAllText($file)
    if ($packages.Extension -contains 'tar.gz') {
        $html = $html -replace '(?m)^[ \t]*(<!--linux-start|linux-end-->)\r?\n', ''
    } else {
        $html = $html -replace '(?s)<!--linux-start.*?linux-end-->', ''
    }
    foreach ($link in $pages) {
        $route = if ($link -eq 'index.html') { '/' } else { '/' + [IO.Path]::GetFileNameWithoutExtension($link) }
        $html = $html.Replace("href=`"$link", "href=`"$route")
    }
    [IO.File]::WriteAllText($file, $html)
}

$homeHtml = [IO.File]::ReadAllText((Join-Path $stage 'index.html'))
$schema = [regex]::Match($homeHtml, '(?s)<script type="application/ld\+json">(.*?)</script>').Groups[1].Value | ConvertFrom-Json
$app = $schema.'@graph' | Where-Object { $_.'@type' -eq 'SoftwareApplication' }
if (!$version -or $app.softwareVersion -ne $version -or !$homeHtml.Contains("Version $version <") -or
    ($app.operatingSystem -contains 'Linux') -ne ($packages.Extension -contains 'tar.gz') -or
    $app.downloadUrl.Count -ne $packages.Count) {
    throw 'Check the homepage version, SoftwareApplication metadata and downloads/version.json before publishing.'
}

# Snapshot only the allowlisted releases outside the Worker asset directory.
$release = New-Item -ItemType Directory -Path (Join-Path $build 'packages')
$files = foreach ($package in $packages) {
    $name = $package.Name
    $archive = Join-Path $release.FullName $name
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "downloads/$name") -Destination $archive
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "downloads/$name.sha256") -Destination "$archive.sha256"
    $expected = Get-VerifiedDigest $archive
    $ext = $package.Extension
    $size = Get-PackageSize $archive
    if (!$homeHtml.Contains("<span data-size=`"$ext`">$size</span>") -or
        !$homeHtml.Contains("<span data-digest=`"$ext`">$expected</span>") -or
        !$homeHtml.Contains("href=`"downloads/$name`"") -or !$homeHtml.Contains("href=`"downloads/$name.sha256`"") -or
        $app.downloadUrl -notcontains "https://commander.monkeytactics.com/downloads/$name") {
        throw "Stale package details for $name. Run website/prepare-download.ps1 before publishing."
    }
    foreach ($filename in $name, "$name.sha256") {
        $key = "monkey-commander/v$version/$filename"
        [pscustomobject]@{
            Name = $filename
            Object = "monkeytactics-downloads/$key"
            Url = "https://downloads.monkeytactics.com/$key"
            Path = Join-Path $release.FullName $filename
            Type = if ($filename -eq $name) { $package.Type } else { 'text/plain' }
            Hash = if ($filename -eq $name) { $expected } else { (Get-FileHash -LiteralPath "$archive.sha256").Hash }
        }
    }
}
$files | ForEach-Object { "/downloads/$($_.Name) $($_.Url) 302" } |
    Set-Content -LiteralPath (Join-Path $stage '_redirects') -Encoding ascii

if ($StageOnly) {
    (Resolve-Path $stage).Path
    return
}
$config = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot 'wrangler.jsonc')).Path
$options = @('deploy', '--config', $config, '--assets', (Resolve-Path $stage).Path)
if ($DryRun) {
    $options += '--dry-run'
} else {
    Publish-ReleaseDownloads $files
    if ($DownloadsOnly) { return }
}
& wrangler @options
if ($LASTEXITCODE -ne 0) { throw "Cloudflare deployment failed with exit code $LASTEXITCODE." }
