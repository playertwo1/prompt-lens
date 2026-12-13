<#
.SYNOPSIS
    Extracts the [workspace.package] version from a Cargo.toml manifest.

.DESCRIPTION
    Scans the specified Cargo.toml file line by line, tracks the [workspace.package]
    section header, and returns the trimmed version string or $null if not found.
#>
[CmdletBinding()]
param(
    [string]$ManifestPath = (Join-Path (Split-Path -Parent $PSScriptRoot) 'Cargo.toml')
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $ManifestPath -PathType Leaf)) {
    return $null
}

$inWorkspacePackage = $false
foreach ($line in Get-Content -LiteralPath $ManifestPath) {
    if ($null -eq $line) {
        continue
    }
    $trimmed = $line.Trim()
    if ($trimmed -match '^\[(.+)\]$') {
        $inWorkspacePackage = ($Matches[1].Trim() -eq 'workspace.package')
        continue
    }
    if ($inWorkspacePackage -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
        $version = $Matches[1].Trim()
        if (-not [string]::IsNullOrWhiteSpace($version)) {
            return $version
        }
    }
}

return $null
