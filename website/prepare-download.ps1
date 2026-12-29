$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$metadata = cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --locked --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw 'Could not read the release version.' }
$version = (($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'monkey-commander').version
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
foreach ($ext in @('zip', 'msi')) {
    $source = Join-Path $root "release/monkey-commander-v$version-windows-x64.$ext"
    $expected = ((Get-Content -LiteralPath "$source.sha256" -Raw).Trim() -split '\s+')[0]
    $name = "monkey-commander-windows-x64.$ext"
    $public = Join-Path $destination $name
    Copy-Item -LiteralPath $source -Destination $public -Force
    $digest = (Get-FileHash -LiteralPath $public -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($digest -ne $expected) { throw "Checksum mismatch for $source" }
    Set-Content -LiteralPath "$public.sha256" -Encoding ascii -Value "$digest  $name"
    $size = ((Get-Item -LiteralPath $public).Length / 1MB).ToString('0.0', [cultureinfo]::InvariantCulture)
    $html = $html -replace "<span data-size=`"$ext`">[^<]*</span>", "<span data-size=`"$ext`">$size MiB</span>"
    $html = $html -replace "<span data-digest=`"$ext`">[^<]*</span>", "<span data-digest=`"$ext`">$digest</span>"
}
[IO.File]::WriteAllText($homepage, $html)
Set-Content -LiteralPath (Join-Path $destination 'version.json') -Encoding ascii -Value (@{ version = $version } | ConvertTo-Json -Compress)
