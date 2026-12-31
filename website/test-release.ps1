#Requires -Version 7.0
# Exercise preparation and staging with synthetic packages, without a build or a Cloudflare account.
param([switch]$KeepFixture)

$ErrorActionPreference = 'Stop'
$testVersion = '0.18.1'
function cargo { @{ packages = @(@{ name = 'monkey-commander'; version = $testVersion }) } | ConvertTo-Json -Compress -Depth 3 }
$LASTEXITCODE = 0
function wrangler { throw 'Staging must never call Wrangler.' }

function New-TestPackage([string]$Suffix, [int]$Size = 1MB) {
    $name = "monkey-commander-v$testVersion-$Suffix"
    $path = Join-Path $fixture "release/$name"
    [IO.File]::WriteAllBytes($path, [byte[]]::new($Size))
    $digest = (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$path.sha256" -Value "$digest  $name" -Encoding ascii
}

function Assert-PrepareFails([string]$Expected) {
    try { & "$site/prepare-download.ps1" }
    catch {
        if ($_.Exception.Message -notmatch $Expected) { throw }
        return
    }
    throw "Expected preparation to fail with '$Expected'."
}

$target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../target'))
$fixture = Join-Path $target "release-test-$([guid]::NewGuid().ToString('N'))"
$site = Join-Path $fixture 'website'
New-Item -ItemType Directory -Path $fixture | Out-Null
try {
    New-Item -ItemType Directory -Path $site, "$fixture/release", "$fixture/output/pdf" | Out-Null
    foreach ($file in 'assets', 'index.html', 'privacy.html', 'third-party-notices.html', 'changelog.template.html',
        'styles.css', 'home.css', 'site-footer.css', 'tour.js', 'robots.txt', 'sitemap.xml', '_headers', 'test-home.cjs',
        'prepare-download.ps1', 'release-downloads.ps1', 'publish-cloudflare.ps1', 'build-changelog.ps1') {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $site -Recurse
    }
    Set-Content -LiteralPath "$fixture/CHANGELOG.md" -Value '# Test release'
    foreach ($format in 'html', 'pdf') {
        Set-Content -LiteralPath "$fixture/output/pdf/Monkey-Commander-User-Guide.$format" -Value 'Test guide'
    }

    New-TestPackage 'windows-x64.msi'
    New-TestPackage 'windows-x64.zip' 2MB
    New-TestPackage 'linux-x86_64-test23.tar.gz'
    Assert-PrepareFails 'linux-x86_64\.tar\.gz'
    New-TestPackage 'linux-x86_64.tar.gz' 26MB
    $checksum = "$fixture/release/monkey-commander-v$testVersion-linux-x86_64.tar.gz.sha256"
    $valid = Get-Content -LiteralPath $checksum
    Set-Content -LiteralPath $checksum -Value ($valid -replace '^[a-f0-9]{64}', ('0' * 64))
    Assert-PrepareFails 'checksum mismatch'
    Set-Content -LiteralPath $checksum -Value $valid

    & "$site/prepare-download.ps1"
    $stage = & "$site/publish-cloudflare.ps1" -StageOnly
    $html = Get-Content -LiteralPath "$stage/index.html" -Raw
    $version = (Get-Content -LiteralPath "$stage/downloads/version.json" -Raw | ConvertFrom-Json).version
    if ($version -ne $testVersion -or !$html.Contains("Version $testVersion <") -or !$html.Contains('id="package-linux"') -or
        !$html.Contains("What’s new in $testVersion<") -or !(Get-Content -LiteralPath "$stage/changelog.html" -Raw).Contains("What’s new in $testVersion<")) {
        throw 'Missing Linux package or incorrect release version on the homepage or changelog.'
    }
    $static = 'version.json', 'Monkey-Commander-User-Guide.html', 'Monkey-Commander-User-Guide.pdf'
    $actual = (Get-ChildItem -LiteralPath "$stage/downloads" -File -Recurse).Name
    if (Compare-Object $static $actual -CaseSensitive) { throw 'Unexpected Worker download files.' }
    if ((Get-ChildItem -LiteralPath $stage -File -Recurse).Name -match '\.(msi|zip|tar\.gz|sha256)$') {
        throw 'Release files leaked into the Worker assets.'
    }
    $expected = foreach ($suffix in 'windows-x64.msi', 'windows-x64.zip', 'linux-x86_64.tar.gz') {
        foreach ($file in "monkey-commander-$suffix", "monkey-commander-$suffix.sha256") {
            "/downloads/$file https://downloads.monkeytactics.com/monkey-commander/v$testVersion/$file 302"
        }
    }
    $redirects = Get-Content -LiteralPath "$stage/_redirects"
    if (Compare-Object $expected $redirects -CaseSensitive) { throw 'Incorrect release redirects.' }
    if ($KeepFixture) { $fixture } else { 'Offline release staging passed.' }
} finally {
    if (!$KeepFixture -and (Resolve-Path -LiteralPath $fixture).Path -ceq $fixture) {
        Remove-Item -LiteralPath $fixture -Recurse -Force
    }
}
