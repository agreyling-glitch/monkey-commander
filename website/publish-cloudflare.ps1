[CmdletBinding()]
param([switch]$DryRun)

$ErrorActionPreference = 'Stop'
$downloads = 'downloads/monkey-commander-windows-x64.zip', 'downloads/monkey-commander-windows-x64.msi'
$publicFiles = @(
    'index.html', 'third-party-notices.html', 'styles.css', 'tour.js',
    'assets/monkey-commander.svg', 'assets/c64-studio.png', 'assets/dual-pane-workspace.png',
    'assets/game-library.png', 'assets/live-screen.png', 'assets/sid-studio.png', 'assets/assembly64.png', 'assets/interactive-menu.png',
    'downloads/version.json', '_headers'
) + @($downloads | ForEach-Object { $_; "$_.sha256" })

# A fresh directory keeps deployment scripts, Git data, and older files off the site.
$target = Join-Path $PSScriptRoot '../target/cloudflare'
$stage = Join-Path $target ([guid]::NewGuid().ToString('N'))
foreach ($file in $publicFiles) {
    $destination = Join-Path $stage $file
    New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $destination
}

& (Join-Path $PSScriptRoot 'build-changelog.ps1') -Destination (Join-Path $stage 'changelog.html')

foreach ($download in $downloads) {
    $archive = Join-Path $stage $download
    $expected = ((Get-Content -LiteralPath "$archive.sha256" -Raw).Trim() -split '\s+')[0]
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
        throw "Checksum mismatch for $download. Run website/prepare-download.ps1 before publishing."
    }
}

$options = @('deploy', '--config', (Join-Path $PSScriptRoot 'wrangler.jsonc'), '--assets', (Resolve-Path $stage).Path)
if ($DryRun) { $options += '--dry-run' }
& wrangler @options
if ($LASTEXITCODE -ne 0) { throw "Cloudflare deployment failed with exit code $LASTEXITCODE." }
