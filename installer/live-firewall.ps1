# Embedded in the executable. The helper supplies data separately from the script.
$ErrorActionPreference = 'Stop'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
$mode = $env:MC_RULE_MODE
if ($mode -notin @('installer', 'review', 'confirm', 'apply')) { exit 1 }
$title = 'Monkey Commander - Live screen firewall'
$app = $env:MC_RULE_PROGRAM
if ($app.StartsWith('\\?\')) { $app = $app.Substring(4) }
$failure = 1
# Live View reads this pipe on a worker. Do not depend on the console code
# page for Unicode adapter names or portable installation paths.
function Write-SetupResult([string]$text) {
    $bytes = [Text.Encoding]::UTF8.GetBytes($text)
    [Console]::OpenStandardOutput().Write($bytes, 0, $bytes.Length)
}
try {
    $address = $env:MC_RULE_HOST
    if ($mode -in @('installer', 'review')) {
        # Live screen can supply a hostname; the rule must use one specific IPv4 address.
        if ($address -and -not ($address -as [ipaddress])) {
            $resolved = [Net.Dns]::GetHostAddresses($address) | Where-Object AddressFamily -eq InterNetwork | Select-Object -First 1
            if ($resolved) { $address = $resolved.IPAddressToString }
        }
    }
    if ($mode -eq 'installer') {
        Add-Type -AssemblyName Microsoft.VisualBasic
        $address = [Microsoft.VisualBasic.Interaction]::InputBox('Enter the wired IPv4 address of your C64 Ultimate.', $title, $address)
        if (-not $address) { exit 0 }
    }
    $ip = $address.Trim() -as [ipaddress]
    if (-not $ip -or $ip.AddressFamily -ne 'InterNetwork' -or $ip.IPAddressToString -ne $address.Trim() -or
        $ip.GetAddressBytes()[0] -in @(0,127) -or $ip.GetAddressBytes()[0] -ge 224) {
        throw 'Enter a single IPv4 address for the Ultimate, such as 192.168.1.64.'
    }
    $address = $ip.IPAddressToString
    $route = Find-NetRoute -RemoteIPAddress $address | Select-Object -First 1
    if (-not $route -or $route.InterfaceIndex -le 0) { throw 'No network route to this Ultimate was found.' }
    $connection = Get-NetConnectionProfile -InterfaceIndex $route.InterfaceIndex | Select-Object -First 1
    $profile = [string]$connection.NetworkCategory
    if ($profile -eq 'DomainAuthenticated') { $profile = 'Domain' }
    if ($profile -notin @('Domain','Private','Public') -or -not $connection.InterfaceAlias) {
        throw 'Windows could not determine the network profile.'
    }
    if ($mode -eq 'review') {
        Write-SetupResult (@{
            address=$address; interface=$connection.InterfaceAlias; index=[uint32]$route.InterfaceIndex
            profile=$profile; program=$app
        } | ConvertTo-Json -Compress)
        exit 0
    }
    $changed = 'The network changed. Review the connection again before allowing video.'
    if ($mode -eq 'installer') {
        Add-Type -AssemblyName System.Windows.Forms
        $message = "Allow Live screen video, sound and Native SID from $address on $($connection.InterfaceAlias) ($profile)?`n`nProgram: $app`nInbound UDP source ports: 53248 (video), 54272 (audio), 6510 (Native SID)"
        if ([Windows.Forms.MessageBox]::Show($message, $title, 'YesNo', 'Question', 'Button2') -ne 'Yes') { exit 0 }
    } elseif ($route.InterfaceIndex -ne [uint32]$env:MC_RULE_INDEX -or $profile -ne $env:MC_RULE_PROFILE -or
        ($mode -eq 'confirm' -and ($connection.InterfaceAlias -ne $env:MC_RULE_INTERFACE -or $app -ne $env:MC_RULE_REVIEWED_PROGRAM))) {
        $failure = 3
        throw $changed
    }
    if ($mode -in @('installer', 'confirm')) {
        # Start the helper through the Windows shell so a declined UAC prompt
        # retains its native error code. Only validated tokens enter Arguments.
        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.UseShellExecute = $true
        $start.Verb = 'RunAs'
        $start.FileName = $app
        $start.Arguments = @('--apply-live-firewall', $address, [uint32]$route.InterfaceIndex, $profile) -join ' '
        try {
            $child = [Diagnostics.Process]::Start($start)
        } catch {
            if ($_.Exception.GetBaseException().NativeErrorCode -eq 1223) { exit 1223 }
            throw
        }
        $child.WaitForExit()
        if ($child.ExitCode -eq 3) { throw $changed }
        if ($child.ExitCode -eq 4) { throw 'An unrelated firewall rule uses the same name.' }
        if ($child.ExitCode -ne 0) { throw 'Windows could not update the firewall rules. Check administrator access and firewall policy.' }
        if ($mode -eq 'installer') {
            [void][Windows.Forms.MessageBox]::Show('The video, audio and Native SID rules are ready. Start or restart the live stream.', $title)
        }
        exit 0
    }
    if ($mode -ne 'apply') { exit 1 }
    $group = 'Monkey Commander Live screen'
    $key = [Text.Encoding]::UTF8.GetBytes($app.ToUpperInvariant())
    $hash = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($key)).Replace('-','')
    $created = @()
    try {
        foreach ($stream in @(@('Video',53248),@('Audio',54272),@('NativeSID',6510))) {
            $name = "MonkeyCommander-Live-$hash-$address-$($stream[0])"
            $scope = @{
                Name=$name; Program=$app; Direction='Inbound'; Action='Allow'; Enabled='True'
                Protocol='UDP'; LocalPort='Any'; RemotePort=$stream[1]; RemoteAddress=$address
                InterfaceAlias=[WildcardPattern]::Escape($connection.InterfaceAlias); Profile=$profile; EdgeTraversalPolicy='Block'
            }
            $existing = Get-NetFirewallRule -PolicyStore PersistentStore -Name $name -ErrorAction SilentlyContinue
            if ($existing) {
                if ($existing.Group -ne $group) {
                    $failure = 4
                    throw 'An unrelated firewall rule uses the same name.'
                }
                Set-NetFirewallRule @scope -PolicyStore PersistentStore | Out-Null
            } else {
                New-NetFirewallRule @scope -PolicyStore PersistentStore -Group $group -DisplayName "Monkey Commander Live $($stream[0]) ($address)" | Out-Null
                $created += $name
            }
        }
    } catch {
        foreach ($name in $created) { Remove-NetFirewallRule -Name $name -PolicyStore PersistentStore }
        throw
    }
} catch {
    if ($mode -eq 'installer') {
        Add-Type -AssemblyName System.Windows.Forms
        [void][Windows.Forms.MessageBox]::Show($_.Exception.Message, $title, 'OK', 'Error')
    } elseif ($mode -ne 'apply') {
        Write-SetupResult $_.Exception.Message
    }
    exit $failure
}
exit 0
