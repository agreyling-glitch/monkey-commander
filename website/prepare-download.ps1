#Requires -Version 7.0
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-downloads.ps1')
$root = Split-Path -Parent $PSScriptRoot
$metadata = cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --locked --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw 'Could not read the release version.' }
$version = (($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'monkey-commander').version
$packages = Get-ReleasePackages $version
# Validate every versioned source before replacing any prepared downloads.
$hashes = @{}
foreach ($package in $packages) {
    $hashes[$package.Name] = Get-VerifiedDigest (Join-Path $root "release/$($package.SourceName)")
}
$destination = Join-Path $PSScriptRoot 'downloads'
New-Item -ItemType Directory -Force -Path $destination | Out-Null
foreach ($format in 'html', 'pdf') {
    $guide = Join-Path $root "output/pdf/Monkey-Commander-User-Guide.$format"
    if (!(Test-Path -LiteralPath $guide -PathType Leaf)) {
        throw "Run node manual/export.cjs to build $guide before preparing the website."
    }
    Copy-Item -LiteralPath $guide -Destination $destination -Force
}
$homepage = Join-Path $PSScriptRoot 'index.html'
$html = [IO.File]::ReadAllText($homepage)
$html = $html -replace '(?<="softwareVersion": ")\d+\.\d+\.\d+', $version
$html = $html -replace '(?<=<span>v|Get |Version )\d+\.\d+\.\d+(?= ?<)', $version
if ($packages.Extension -contains 'tar.gz' -and $html.Contains('<!--linux-start')) {
    $html = $html -replace '(?m)^[ \t]*(<!--linux-start|linux-end-->)\r?\n', ''
    $html = $html.Replace('"operatingSystem": "Windows"', '"operatingSystem": ["Windows", "Linux"]')
    $html = $html.Replace('<span data-platforms>Windows x64</span>', '<span data-platforms>Windows x64 · Linux x86-64</span>')
}
$urls = $packages | ForEach-Object { '"https://commander.monkeytactics.com/downloads/' + $_.Name + '"' }
$html = $html -replace '(?s)("downloadUrl": \[\s*)[^\]]*?(\s*\])', ('${1}' + ($urls -join ",`n          ") + '${2}')
foreach ($package in $packages) {
    $source = Join-Path $root "release/$($package.SourceName)"
    $name = $package.Name
    $public = Join-Path $destination $name
    Copy-Item -LiteralPath $source -Destination $public -Force
    $digest = (Get-FileHash -LiteralPath $public -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($digest -ne $hashes[$name]) { throw "Checksum mismatch for $source" }
    Set-Content -LiteralPath "$public.sha256" -Encoding ascii -Value "$digest  $name"
    $size = Get-PackageSize $public
    $ext = $package.Extension
    $match = [regex]::Escape($ext)
    $html = $html -replace "<span data-size=`"$match`">[^<]*</span>", "<span data-size=`"$ext`">$size</span>"
    $html = $html -replace "<span data-digest=`"$match`">[^<]*</span>", "<span data-digest=`"$ext`">$digest</span>"
}
[IO.File]::WriteAllText($homepage, $html)
Set-Content -LiteralPath (Join-Path $destination 'version.json') -Encoding ascii -Value (@{ version = $version } | ConvertTo-Json -Compress)
