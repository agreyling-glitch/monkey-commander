$ErrorActionPreference = 'Stop'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
$base = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', '__REGISTRY_VIEW__')
$key = $base.OpenSubKey('Software\Monkey Commander')
if (-not $key) { exit 0 }
$folder = $key.GetValue('InstallFolder')
if (-not $folder) { exit 0 }
$program = [IO.Path]::Combine($folder, 'monkey-commander.exe')
try {
    $rules = Get-NetFirewallRule -PolicyStore PersistentStore -Group 'Monkey Commander Live screen'
} catch {
    # The optional Live screen rules may never have been installed. Windows
    # PowerShell otherwise returns 1 to MSI when this lookup finds no rules.
    if ($_.FullyQualifiedErrorId -eq 'CmdletizationQuery_NotFound_RuleGroup,Get-NetFirewallRule') { exit 0 }
    throw
}
foreach ($rule in $rules) {
    if (($rule | Get-NetFirewallApplicationFilter).Program -eq $program) {
        $rule | Remove-NetFirewallRule
    }
}
exit 0
