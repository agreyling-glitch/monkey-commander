# Read-only hint for a silent video receiver. Check this executable's rules, including
# manual ones. A matching rule cannot prove that a packet crossed the firewall.
# See live_firewall::Finding. 10 missing, 11 configured, 12 off, 13 managed, 1 unknown.
$ErrorActionPreference = 'Stop'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
try {
    $app = $env:MC_RULE_PROGRAM
    if ($app.StartsWith('\\?\')) { $app = $app.Substring(4) }
    $address = $env:MC_RULE_HOST
    $ip = $address -as [ipaddress]
    if (-not $app -or -not $ip -or $ip.AddressFamily -ne 'InterNetwork' -or
        $ip.IPAddressToString -ne $address -or $ip.GetAddressBytes()[0] -in @(0,127) -or
        $ip.GetAddressBytes()[0] -ge 224) { exit 1 }

    $route = Find-NetRoute -RemoteIPAddress $address | Select-Object -First 1
    if (-not $route) { exit 1 }
    $connection = Get-NetConnectionProfile -InterfaceIndex $route.InterfaceIndex
    $profile = [string]$connection.NetworkCategory
    if ($profile -eq 'DomainAuthenticated') { $profile = 'Domain' }
    if ($profile -notin @('Domain','Private','Public') -or -not $connection.InterfaceAlias) { exit 1 }
    $policy = Get-NetFirewallProfile -PolicyStore ActiveStore -Name $profile
    if ($policy.Enabled -eq 'False' -or $policy.DisabledInterfaceAliases -contains $connection.InterfaceAlias) { exit 12 }
    if ($policy.Enabled -ne 'True') { exit 1 }
    if ($policy.AllowInboundRules -eq 'False' -or $policy.AllowLocalFirewallRules -eq 'False') { exit 13 }

    try {
        $filters = Get-NetFirewallApplicationFilter -PolicyStore ActiveStore -Program ([WildcardPattern]::Escape($app))
    } catch {
        # No rules for this program is distinct from a failed/denied query.
        if ($_.FullyQualifiedErrorId -notlike 'CmdletizationQuery_NotFound_AppPath,*') { exit 1 }
        $filters = @()
    }
    $allowed = $false
    $uncertain = $false
    $rules = $filters | Where-Object Program -eq $app | Get-NetFirewallRule -PolicyStore ActiveStore
    foreach ($rule in $rules) {
        if ($rule.Direction -ne 'Inbound' -or $rule.Enabled -ne 'True') { continue }
        if ($rule.Profile -ne 'Any' -and ([string]$rule.Profile -split ',\s*') -notcontains $profile) { continue }
        $port = $rule | Get-NetFirewallPortFilter
        if ($port.Protocol -notin @('Any','UDP','17')) { continue }
        if ($port.RemotePort -notcontains 'Any' -and $port.RemotePort -notcontains '53248') {
            if ($port.RemotePort -match '-') { $uncertain = $true }
            continue
        }
        $interfaces = ($rule | Get-NetFirewallInterfaceFilter).InterfaceAlias
        if ($interfaces -notcontains 'Any' -and $interfaces -notcontains $connection.InterfaceAlias) { continue }
        $scope = $rule | Get-NetFirewallAddressFilter
        if ($scope.RemoteAddress -notcontains 'Any' -and $scope.RemoteAddress -notcontains $address) {
            if ($scope.RemoteAddress -match '[^0-9.]') { $uncertain = $true }
            continue
        }
        # Avoid guessing about restricted rules or a dynamically chosen local port.
        if ($rule.PrimaryStatus -ne 'OK' -or $port.LocalPort -ne 'Any' -or $scope.LocalAddress -ne 'Any' -or
            ($rule | Get-NetFirewallServiceFilter).Service -ne 'Any' -or
            ($rule | Get-NetFirewallInterfaceTypeFilter).InterfaceType -ne 'Any') {
            $uncertain = $true
            continue
        }
        if ($rule.Action -eq 'Block') { exit 13 }
        if ($rule.Action -eq 'Allow') { $allowed = $true }
    }
    if ($uncertain) { exit 1 }
    if ($policy.DefaultInboundAction -eq 'Allow') { exit 12 }
    if ($allowed) { exit 11 }
    if ($policy.DefaultInboundAction -eq 'Block') { exit 10 }
} catch { exit 1 }
exit 1
