# Embedded in the executable. The helper supplies data separately from the script.
$ErrorActionPreference = 'Stop'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
Add-Type -AssemblyName System.Windows.Forms
$title = 'Monkey Commander - Live screen firewall'
$app = $env:MC_RULE_PROGRAM
if ($app.StartsWith('\\?\')) { $app = $app.Substring(4) }
$apply = $env:MC_RULE_APPLY -eq '1'
try {
    $address = $env:MC_RULE_HOST
    if (-not $apply) {
        Add-Type -AssemblyName Microsoft.VisualBasic
        # Live screen can supply a hostname; the rule must use one specific IPv4 address.
        if ($address -and -not ($address -as [ipaddress])) {
            $resolved = [Net.Dns]::GetHostAddresses($address) | Where-Object AddressFamily -eq InterNetwork | Select-Object -First 1
            if ($resolved) { $address = $resolved.IPAddressToString }
        }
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
    if (-not $route) { throw 'No network route to this Ultimate was found.' }
    $connection = Get-NetConnectionProfile -InterfaceIndex $route.InterfaceIndex | Select-Object -First 1
    $profile = [string]$connection.NetworkCategory
    if ($profile -eq 'DomainAuthenticated') { $profile = 'Domain' }
    if ($profile -notin @('Domain','Private','Public')) { throw 'Windows could not determine the network profile.' }
    if (-not $apply) {
        $message = "Allow Live screen video, sound and Native SID from $address on $($connection.InterfaceAlias) ($profile)?`n`nProgram: $app`nInbound UDP source ports: 53248 (video), 54272 (audio), 6510 (Native SID)"
        if ([Windows.Forms.MessageBox]::Show($message, $title, 'YesNo', 'Question', 'Button2') -ne 'Yes') { exit 0 }
        $child = Start-Process -FilePath $app -ArgumentList @('--apply-live-firewall', $address, $route.InterfaceIndex, $profile) -Verb RunAs -Wait -PassThru
        if ($child.ExitCode -ne 0) { exit 1 }
        [void][Windows.Forms.MessageBox]::Show('The video, audio and Native SID rules are ready. Start or restart the live stream.', $title)
        exit 0
    }
    if ($route.InterfaceIndex -ne [int]$env:MC_RULE_INDEX -or $profile -ne $env:MC_RULE_PROFILE) {
        throw 'The network changed. Open Configure firewall again to confirm the new connection.'
    }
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
                if ($existing.Group -ne $group) { throw 'An unrelated firewall rule uses the same name.' }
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
    [void][Windows.Forms.MessageBox]::Show($_.Exception.Message, $title, 'OK', 'Error')
    exit 1
}
exit 0
