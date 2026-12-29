#Requires -Version 7.0
[CmdletBinding()]
param([string]$Destination = (Join-Path $PSScriptRoot 'changelog.html'))

$ErrorActionPreference = 'Stop'
$source = Join-Path $PSScriptRoot '../CHANGELOG.md'
$notes = (ConvertFrom-Markdown -LiteralPath $source).Html
# Leave the placeholder in the source but omit it from the public page when empty.
$notes = $notes -replace '<h2 id="unreleased">\[Unreleased\]</h2>\s*(?=<h2 )', ''
$template = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'changelog.template.html') -Raw -Encoding utf8
[IO.File]::WriteAllText($Destination, $template.Replace('<!-- CHANGELOG -->', $notes))
