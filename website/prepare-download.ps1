$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$metadata = cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --locked --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw 'Could not read the release version.' }
$version = (($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'monkey-commander').version
$destination = Join-Path $PSScriptRoot 'downloads'
New-Item -ItemType Directory -Force -Path $destination | Out-Null
foreach ($ext in @('zip', 'msi')) {
    $source = Join-Path $root "release/monkey-commander-v$version-windows-x64.$ext"
    $expected = ((Get-Content -LiteralPath "$source.sha256" -Raw).Trim() -split '\s+')[0]
    $name = "monkey-commander-windows-x64.$ext"
    $public = Join-Path $destination $name
    Copy-Item -LiteralPath $source -Destination $public -Force
    $digest = (Get-FileHash -LiteralPath $public -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($digest -ne $expected) { throw "Checksum mismatch for $source" }
    Set-Content -LiteralPath "$public.sha256" -Encoding ascii -Value "$digest  $name"
}
Set-Content -LiteralPath (Join-Path $destination 'version.json') -Encoding ascii -Value (@{ version = $version } | ConvertTo-Json -Compress)
