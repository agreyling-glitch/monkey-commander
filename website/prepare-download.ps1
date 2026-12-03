param([string]$Executable = (Join-Path $PSScriptRoot '..\release\monkey-commander.exe'))

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$destination = Join-Path $PSScriptRoot 'downloads'
New-Item -ItemType Directory -Force -Path $destination | Out-Null
$name = 'monkey-commander-windows-x64.zip'
$archive = Join-Path $destination $name
$stage = Join-Path $destination ([Guid]::NewGuid().ToString('N') + '.zip')
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open($stage, 'Create')
try {
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Resolve-Path $Executable).Path, 'monkey-commander.exe') | Out-Null
    foreach ($file in @('README.md', 'CHANGELOG.md', 'LICENSE', 'THIRD-PARTY-NOTICES.txt')) {
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $root $file), $file) | Out-Null
    }
} finally {
    $zip.Dispose()
}
$digest = (Get-FileHash -LiteralPath $stage -Algorithm SHA256).Hash.ToLowerInvariant()
Move-Item -LiteralPath $stage -Destination $archive -Force
Set-Content -LiteralPath "$archive.sha256" -Encoding ascii -Value "$digest  $name"
