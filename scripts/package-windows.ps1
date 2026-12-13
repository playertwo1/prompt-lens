<#
.SYNOPSIS
    Packages PromptLens Windows x64 release artifacts (ZIP, standalone EXE, and SHA256SUMS.txt).

.DESCRIPTION
    Reusable locally (offline) and in GitHub Actions. Produces:
      - PromptLens-<Tag>-windows-x64.zip (contains promptlens.exe, promptlens.ico, install-local.ps1)
      - PromptLens-<Tag>-windows-x64.exe (standalone binary)
      - SHA256SUMS.txt (lowercase SHA-256 checksums for both artifacts)
#>
[CmdletBinding()]
param(
    [string]$Tag,
    [string]$BinaryPath = (Join-Path $PSScriptRoot '..\target\release\promptlens.exe'),
    [string]$OutputDir = (Join-Path $PSScriptRoot '..\dist\release')
)

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cargoTomlPath = Join-Path $repoRoot 'Cargo.toml'
$iconPath = Join-Path $repoRoot 'assets\promptlens.ico'
$installerPath = Join-Path $repoRoot 'scripts\install-local.ps1'
$versionParserPath = Join-Path $PSScriptRoot 'get-workspace-version.ps1'

if (-not $Tag) {
    $cargoVersion = & $versionParserPath -ManifestPath $cargoTomlPath
    if (-not $cargoVersion) {
        throw "Could not parse [workspace.package] version from $cargoTomlPath"
    }
    $Tag = "v$cargoVersion"
}

if ($Tag -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') {
    throw "Tag '$Tag' must match '^v[0-9]+\.[0-9]+\.[0-9]+$'."
}

foreach ($required in @($BinaryPath, $iconPath, $installerPath)) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf)) {
        throw "Required file not found: $required"
    }
}

$resolvedBinary = (Resolve-Path -LiteralPath $BinaryPath).Path
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
$resolvedOutput = (Resolve-Path -LiteralPath $OutputDir).Path

$zipName = "PromptLens-$Tag-windows-x64.zip"
$exeName = "PromptLens-$Tag-windows-x64.exe"
$zipPath = Join-Path $resolvedOutput $zipName
$exePath = Join-Path $resolvedOutput $exeName
$sumsPath = Join-Path $resolvedOutput 'SHA256SUMS.txt'

$stagingDir = Join-Path $resolvedOutput "_staging-$Tag"
if (Test-Path -LiteralPath $stagingDir) {
    Remove-Item -LiteralPath $stagingDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stagingDir | Out-Null

try {
    Copy-Item -LiteralPath $resolvedBinary -Destination (Join-Path $stagingDir 'promptlens.exe') -Force
    Copy-Item -LiteralPath $iconPath -Destination (Join-Path $stagingDir 'promptlens.ico') -Force
    Copy-Item -LiteralPath $installerPath -Destination (Join-Path $stagingDir 'install-local.ps1') -Force

    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    Compress-Archive -Path (Join-Path $stagingDir '*') -DestinationPath $zipPath -CompressionLevel Optimal
    Copy-Item -LiteralPath $resolvedBinary -Destination $exePath -Force

    $lines = foreach ($artifact in @($zipPath, $exePath)) {
        $hash = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        $fileName = Split-Path -Leaf $artifact
        "$hash  $fileName"
    }
    [System.IO.File]::WriteAllText($sumsPath, ($lines -join "`n") + "`n", [System.Text.UTF8Encoding]::new($false))

    Write-Host "Packaged Windows x64 release artifacts in ${resolvedOutput}:"
    Write-Host "  - $zipName"
    Write-Host "  - $exeName"
    Write-Host "  - SHA256SUMS.txt"
}
finally {
    if (Test-Path -LiteralPath $stagingDir) {
        Remove-Item -LiteralPath $stagingDir -Recurse -Force
    }
}
