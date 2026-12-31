# Writes WinGet manifests (version, installer and defaultLocale) for the
# MSI packages of a release, in the folder layout of microsoft/winget-pkgs:
#   <OutDir>/manifests/m/MonkeyCommander/MonkeyCommander/<version>/
# Hashes come from the .msi.sha256 files next to the packages; the ProductCode is read
# from each MSI so winget can match the installed program.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Version,
    [Parameter(Mandatory)] [string]$Repository,
    [string]$ReleaseDir = 'release',
    [string]$OutDir = 'release/winget'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$id = 'MonkeyCommander.MonkeyCommander'
$schema = '1.28.0'
$upgradeCode = '{94D51782-8AFA-4E09-B9C9-2BA8D19235A9}'
$tag = "v$Version"
$base = "https://github.com/$Repository/releases/download/$tag"

function Get-MsiProperty([string]$Path, [string]$Name) {
    try {
        $installer = New-Object -ComObject WindowsInstaller.Installer
        $db = $installer.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', $null, $installer, @((Resolve-Path $Path).Path, 0))
        $view = $db.GetType().InvokeMember('OpenView', 'InvokeMethod', $null, $db, @("SELECT Value FROM Property WHERE Property='$Name'"))
        $view.GetType().InvokeMember('Execute', 'InvokeMethod', $null, $view, $null) | Out-Null
        $record = $view.GetType().InvokeMember('Fetch', 'InvokeMethod', $null, $view, $null)
        if ($record) { return $record.GetType().InvokeMember('StringData', 'GetProperty', $null, $record, 1) }
    } catch {
        Write-Warning "Could not read $Name from ${Path}: $_"
    }
    return $null
}

$installers = foreach ($arch in 'x64', 'x86') {
    # Only 0.18.0 needed separately named installers for the uninstall fix.
    $revision = if ($Version -eq '0.18.0') { '-rev2' } else { '' }
    $name = "monkey-commander-v$Version-windows-$arch$revision.msi"
    $msi = Join-Path $ReleaseDir $name
    $sumFile = "$msi.sha256"
    if (-not (Test-Path -LiteralPath $sumFile)) { throw "Missing $sumFile" }
    $sha = ((Get-Content -LiteralPath $sumFile -Raw).Trim() -split '\s+')[0].ToUpperInvariant()
    if ($sha -notmatch '^[0-9A-F]{64}$') { throw "Bad checksum in $sumFile" }
    $entry = @"
  - Architecture: $arch
    InstallerUrl: $base/$name
    InstallerSha256: $sha
"@
    if (Test-Path -LiteralPath $msi) {
        if ((Get-FileHash -LiteralPath $msi).Hash -ne $sha) { throw "Checksum mismatch for $msi" }
        if ((Get-MsiProperty $msi 'ProductVersion') -ne $Version -or
            (Get-MsiProperty $msi 'UpgradeCode') -ne $upgradeCode) { throw "Unexpected MSI version or upgrade code for $msi" }
        $code = Get-MsiProperty $msi 'ProductCode'
        if (!$code) { throw "Missing product code for $msi" }
        $entry += "`n    ProductCode: '$code'"
    }
    $entry
}

$dir = Join-Path $OutDir "manifests/m/MonkeyCommander/MonkeyCommander/$Version"
# absolute: .NET resolves relative paths against the process folder, not the PowerShell location
$dir = (New-Item -ItemType Directory -Path $dir -Force).FullName
$header = "# yaml-language-server: `$schema=https://aka.ms/winget-manifest"

$versionYaml = @"
$header.version.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $Version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
"@

$installerYaml = @"
$header.installer.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $Version
InstallerLocale: en-US
InstallerType: wix
Scope: machine
InstallModes:
  - interactive
  - silent
  - silentWithProgress
UpgradeBehavior: install
AppsAndFeaturesEntries:
  - UpgradeCode: '$upgradeCode'
Installers:
$($installers -join "`n")
ManifestType: installer
ManifestVersion: $schema
"@

$localeYaml = @"
$header.defaultLocale.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $Version
PackageLocale: en-US
Publisher: Monkey Commander
PublisherSupportUrl: https://github.com/$Repository/issues
PrivacyUrl: https://commander.monkeytactics.com/privacy
PackageName: Monkey Commander
PackageUrl: https://commander.monkeytactics.com/
License: MIT
LicenseUrl: https://github.com/$Repository/blob/$tag/LICENSE
ShortDescription: A dual-pane file manager with network transfers, C64 Ultimate support and Commodore disk image tools.
Description: |-
  Browse folders in two tabbed panes, queue file operations and transfer files over FTP, SFTP and SMB.
  Connect to a C64 Ultimate to manage files, view live video, listen to stereo audio and work with Commodore disk images.
Moniker: monkey-commander
Tags:
  - c64
  - c64-ultimate
  - commodore
  - disk-images
  - dual-pane
  - file-manager
  - ftp
  - sftp
  - smb
ReleaseNotesUrl: https://github.com/$Repository/releases/tag/$tag
ManifestType: defaultLocale
ManifestVersion: $schema
"@

$utf8 = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $dir "$id.yaml"), $versionYaml.Replace("`r`n", "`n") + "`n", $utf8)
[IO.File]::WriteAllText((Join-Path $dir "$id.installer.yaml"), $installerYaml.Replace("`r`n", "`n") + "`n", $utf8)
[IO.File]::WriteAllText((Join-Path $dir "$id.locale.en-US.yaml"), $localeYaml.Replace("`r`n", "`n") + "`n", $utf8)
Write-Host "winget manifests: $dir"
