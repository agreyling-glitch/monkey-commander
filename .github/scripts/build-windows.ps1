[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('i686-pc-windows-msvc', 'x86_64-pc-windows-msvc')]
    [string]$Target,
    [AllowEmptyString()]
    [string]$ReleaseTag = '',
    # Build only the ZIP (no WiX Toolset needed).
    [switch]$SkipMsi
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    $metadataJson = cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Failed to read Cargo metadata.' }
    $metadata = $metadataJson | ConvertFrom-Json
    $package = $metadata.packages | Where-Object name -eq 'monkey-commander'
    $version = $package.version
    if ($ReleaseTag -and $ReleaseTag -cne "v$version") {
        throw "Release tag '$ReleaseTag' must match Cargo.toml version 'v$version'."
    }

    # Windows integration tests share shell state; avoid concurrent shell calls.
    cargo test --workspace --locked --target $Target -- --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed; release build cancelled.' }

    cargo build --release --locked --target $Target --bin monkey-commander
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }

    $arch = if ($Target -eq 'i686-pc-windows-msvc') { 'x86' } else { 'x64' }
    $packageDir = "release/windows-$arch"
    New-Item -ItemType Directory -Path $packageDir -Force | Out-Null
    $exe = Join-Path $metadata.target_directory "$Target/release/monkey-commander.exe"

    # Check the PE machine field so an incorrectly targeted binary cannot ship.
    $stream = [IO.File]::OpenRead($exe)
    $reader = [IO.BinaryReader]::new($stream)
    try {
        $stream.Position = 0x3c
        $peOffset = $reader.ReadInt32()
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550) { throw 'Invalid PE signature.' }
        $machine = $reader.ReadUInt16()
        $expected = if ($arch -eq 'x86') { 0x014c } else { 0x8664 }
        if ($machine -ne $expected) { throw "Unexpected executable architecture: $machine." }
    } finally {
        $reader.Dispose()
    }

    $stagedExe = Join-Path $packageDir 'monkey-commander.exe'
    if (-not (Test-Path -LiteralPath $stagedExe) -or
        (Get-FileHash -LiteralPath $stagedExe).Hash -ne (Get-FileHash -LiteralPath $exe).Hash) {
        Copy-Item -LiteralPath $exe -Destination $stagedExe -Force
    }
    if ($arch -eq 'x64') {
        try {
            Copy-Item -LiteralPath $exe -Destination 'release/monkey-commander.exe' -Force
        } catch [System.IO.IOException] {
            if (($_.Exception.HResult -band 0xffff) -notin 32, 33) { throw }
            Write-Warning "The top-level test executable is in use. The new build is at $packageDir/monkey-commander.exe."
        }
    }
    $docs = 'README.md', 'CHANGELOG.md', 'LICENSE', 'THIRD-PARTY-NOTICES.txt'
    Copy-Item -LiteralPath $docs -Destination $packageDir -Force
    $archive = "release/monkey-commander-v$version-windows-$arch.zip"
    $contents = @('monkey-commander.exe') + $docs | ForEach-Object { Join-Path $packageDir $_ }
    Compress-Archive -LiteralPath $contents -DestinationPath $archive -Force
    # The website serves static files up to 25 MiB. Keep the standard ZIP
    # format for Explorer, but use a stronger Deflate encoder when needed.
    if ($arch -eq 'x64' -and (Get-Item -LiteralPath $archive).Length -gt 25MB) {
        $sevenZip = Get-Command 7z.exe -CommandType Application -ErrorAction SilentlyContinue
        $encoder = if ($sevenZip) { $sevenZip.Source } else { Join-Path $env:ProgramFiles '7-Zip/7z.exe' }
        if (Test-Path -LiteralPath $encoder) {
            $compact = Join-Path $metadata.target_directory "$([guid]::NewGuid()).zip"
            Push-Location -LiteralPath $packageDir
            try {
                & $encoder a -tzip -mm=Deflate -mx=9 -bso0 $compact monkey-commander.exe @docs
                if ($LASTEXITCODE -ne 0) { throw 'Could not compress the portable ZIP.' }
            } finally {
                Pop-Location
            }
            Move-Item -LiteralPath $compact -Destination $archive -Force
        }
        if ((Get-Item -LiteralPath $archive).Length -gt 25MB) {
            Write-Warning 'Portable ZIP exceeds the website limit of 25 MiB. Check 7-Zip and the embedded assets before staging.'
        }
    }
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($archive))" |
        Set-Content -LiteralPath "$archive.sha256" -Encoding ascii
    Write-Host "Package ready: $archive"

    if (-not $SkipMsi) {
        # MSI installer (WiX Toolset v5: `dotnet tool install --global wix --version 5.0.2`
        # and `wix extension add --global WixToolset.UI.wixext/5.0.2`).
        if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
            throw 'WiX Toolset (wix) is not installed; install it or pass -SkipMsi.'
        }
        # MSI ProductVersion is numeric only: 0.2.0-rc.1 -> 0.2.0
        $msiVersion = ($version -split '[-+]')[0]
        $wixDir = Join-Path $metadata.target_directory "wix/$arch"
        New-Item -ItemType Directory -Path $wixDir -Force | Out-Null

        # License page of the installer: LICENSE as plain RTF
        $intro = 'Monkey Commander is based on Quokka File Manager by Natterum.'
        $licenseText = $intro + "`r`n`r`n" + (Get-Content -LiteralPath LICENSE -Raw -Encoding utf8)
        $escaped = $licenseText.Replace('\', '\\').Replace('{', '\{').Replace('}', '\}')
        $escaped = $escaped -replace "`r?`n", "\par`r`n"
        $rtf = '{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\fs18' + "`r`n" + $escaped + "`r`n}"
        $licenseRtf = Join-Path $wixDir 'License.rtf'
        Set-Content -LiteralPath $licenseRtf -Value $rtf -Encoding ascii

        # Windows Installer stores the entire Icon source in the MSI. Extract
        # the app icon so Add/Remove Programs does not embed a second executable.
        Add-Type -AssemblyName System.Drawing
        $iconPath = Join-Path $wixDir 'monkey-commander.ico'
        $icon = [Drawing.Icon]::ExtractAssociatedIcon($exe)
        $iconFile = [IO.File]::Create($iconPath)
        try { $icon.Save($iconFile) } finally { $iconFile.Dispose(); $icon.Dispose() }

        $msi = "release/monkey-commander-v$version-windows-$arch.msi"
        $view = if ($arch -eq 'x64') { 'Registry64' } else { 'Registry32' }
        $cleanup = (Get-Content installer/remove-live-firewall.ps1 -Raw).Replace('__REGISTRY_VIEW__', $view)
        $encodedCleanup = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cleanup))
        wix build installer/monkey-commander.wxs -arch $arch -ext WixToolset.UI.wixext `
            -d "Version=$msiVersion" -d "ExePath=$packageDir/monkey-commander.exe" `
            -d "ReadmePath=README.md" -d "ChangelogPath=CHANGELOG.md" -d "LicensePath=LICENSE" `
            -d "LicenseRtf=$licenseRtf" -d "FirewallCleanup=$encodedCleanup" -d "IconPath=$iconPath" -intermediatefolder $wixDir -o $msi
        if ($LASTEXITCODE -ne 0) { throw 'MSI build failed.' }
        Remove-Item -LiteralPath ([IO.Path]::ChangeExtension($msi, '.wixpdb')) -ErrorAction SilentlyContinue
        $hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $([IO.Path]::GetFileName($msi))" |
            Set-Content -LiteralPath "$msi.sha256" -Encoding ascii
        Write-Host "Installer ready: $msi"
    }
} finally {
    Pop-Location
}
