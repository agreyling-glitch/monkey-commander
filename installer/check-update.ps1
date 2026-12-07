$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.Windows.Forms
$title = 'Monkey Commander updates'
$repository = 'agreyling-glitch/monkey-commander'

function Show-UpdateMessage([string]$message, [string]$icon) {
    [void][Windows.Forms.MessageBox]::Show($message, $title, 'OK', $icon)
}

function Find-Installer($release, [string]$arch) {
    if ($release.tag_name -cnotmatch '^v(\d+\.\d+\.\d+)$') { throw 'Unrecognized release version.' }
    $version = [version]$Matches[1]
    if ($version -le [version]$env:MC_VERSION) { return }
    $name = "monkey-commander-$($release.tag_name)-windows-$arch.msi"
    $asset = @($release.assets | Where-Object name -ceq $name)
    if ($asset.Count -ne 1) { throw "Version $version has no Windows installer for $arch." }
    $url = "https://github.com/$repository/releases/download/$($release.tag_name)/$name"
    if ($asset[0].browser_download_url -cne $url -or $asset[0].digest -cnotmatch '^sha256:([a-f0-9]{64})$') {
        throw 'The release has no verified installer download.'
    }
    [pscustomobject]@{ Version = $version; Url = $url; Hash = $Matches[1] }
}

$path = $null
$lock = $null
try {
    $parent = [Diagnostics.Process]::GetProcessById([int]$env:MC_PARENT_PID)
    $null = $parent.Handle
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $release = Invoke-RestMethod "https://api.github.com/repos/$repository/releases/latest" -TimeoutSec 30 -UserAgent 'Monkey-Commander-Updater'
    $installer = Find-Installer $release $env:MC_ARCH
    if ($parent.HasExited) { return }
    if (!$installer) {
        Show-UpdateMessage "Monkey Commander $env:MC_VERSION is up to date." 'Information'
        return
    }
    $prompt = "Version $($installer.Version) is ready. Download it and open Windows Setup? Monkey Commander will close when Setup opens.`n`nIf you run a portable copy, Setup installs a separate copy."
    if ([Windows.Forms.MessageBox]::Show($prompt, $title, 'YesNo', 'Question', 'Button2') -ne 'Yes') { return }

    if ($parent.HasExited) { return }
    [Console]::WriteLine("downloading $($installer.Version)")
    $path = Join-Path ([IO.Path]::GetTempPath()) ("MonkeyCommander-" + [guid]::NewGuid() + ".msi")
    Invoke-WebRequest -UseBasicParsing $installer.Url -OutFile $path -TimeoutSec 900
    $lock = [IO.File]::OpenRead($path)
    if ((Get-FileHash -InputStream $lock -Algorithm SHA256).Hash -ne $installer.Hash) {
        throw 'The downloaded installer failed its SHA-256 check.'
    }
    if ($parent.HasExited) { return }
    $setup = Start-Process -FilePath (Join-Path ([Environment]::SystemDirectory) 'msiexec.exe') -ArgumentList "/i `"$path`"" -PassThru
    [Console]::WriteLine("setup-opened")
    $setup.WaitForExit()
    if ($setup.ExitCode -notin 0, 1602, 1641, 3010) { throw "Windows Installer returned error $($setup.ExitCode)." }
} catch {
    Show-UpdateMessage $_.Exception.Message 'Error'
} finally {
    if ($lock) { $lock.Dispose() }
    if ($path -and (Test-Path -LiteralPath $path)) { Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue }
}
