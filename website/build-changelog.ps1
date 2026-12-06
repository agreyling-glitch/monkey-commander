#Requires -Version 7.0
[CmdletBinding()]
param([string]$Destination = (Join-Path $PSScriptRoot 'changelog.html'))

$ErrorActionPreference = 'Stop'
$source = Join-Path $PSScriptRoot '../CHANGELOG.md'
$notes = (ConvertFrom-Markdown -LiteralPath $source).Html
$template = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'changelog.template.html') -Raw -Encoding utf8
[IO.File]::WriteAllText($Destination, $template.Replace('<!-- CHANGELOG -->', $notes))
