<#
.SYNOPSIS
    Instala o PromptLens como programa nativo do Windows para o usuario atual.

.DESCRIPTION
    Instala promptlens.exe em %LOCALAPPDATA%\PromptLens, cria atalhos no Menu Iniciar e
    Area de Trabalho, registra em Aplicativos Instalados (Desinstalar/Alterar programas)
    e em App Paths (Win+R -> promptlens).
    Seus dados ficam em %APPDATA%\PromptLens e chaves no Gerenciador de Credenciais.
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'PromptLens'),
    [string]$StartMenuDir = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'),
    [switch]$NoShortcut,
    [switch]$NoDesktop,
    [switch]$AutoStart,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$appName = 'PromptLens'
$target = Join-Path $InstallDir 'promptlens.exe'
$icoTarget = Join-Path $InstallDir 'promptlens.ico'
$uninstaller = Join-Path $InstallDir 'uninstall.ps1'
$startShortcut = Join-Path $StartMenuDir 'PromptLens.lnk'
$desktopDir = [Environment]::GetFolderPath('Desktop')
$desktopShortcut = Join-Path $desktopDir 'PromptLens.lnk'

$uninstallRegKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptLens'
$appPathsRegKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\promptlens.exe'
$runRegKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

function Stop-Installed {
    Get-Process -Name promptlens -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and ($_.Path -ieq $target) } |
        ForEach-Object { $_.Kill(); $_.WaitForExit(5000) | Out-Null }
}

if ($Uninstall) {
    Stop-Installed
    if (Test-Path $startShortcut) { Remove-Item $startShortcut -Force }
    if (Test-Path $desktopShortcut) { Remove-Item $desktopShortcut -Force }
    if (Test-Path $uninstallRegKey) { Remove-Item $uninstallRegKey -Recurse -Force }
    if (Test-Path $appPathsRegKey) { Remove-Item $appPathsRegKey -Recurse -Force }
    if (Test-Path $runRegKey) {
        Remove-ItemProperty -Path $runRegKey -Name $appName -ErrorAction SilentlyContinue
    }
    if (Test-Path $InstallDir) { Remove-Item $InstallDir -Recurse -Force }
    Write-Host "PromptLens desinstalado. Seus dados em $env:APPDATA\PromptLens foram preservados."
    return
}

$candidates = @(
    (Join-Path $PSScriptRoot 'promptlens.exe'),
    (Join-Path $PSScriptRoot '..\target\release\promptlens.exe'),
    (Join-Path $PSScriptRoot '..\dist\PromptLens-win64\promptlens.exe'),
    (Join-Path $PSScriptRoot '..\promptlens.exe')
)
$source = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $source) {
    throw "promptlens.exe nao encontrado. Rode 'cargo build --release' primeiro."
}
function Get-AppVersion {
    param(
        [Parameter(Mandatory)]
        [string]$BinaryPath
    )

    $productVersion = (Get-Item -LiteralPath $BinaryPath).VersionInfo.ProductVersion
    if (-not [string]::IsNullOrWhiteSpace($productVersion)) {
        return $productVersion.Trim()
    }

    $cargoCandidates = @(
        (Join-Path $PSScriptRoot '..\Cargo.toml'),
        (Join-Path $PSScriptRoot 'Cargo.toml')
    )
    foreach ($cargoPath in $cargoCandidates) {
        if (Test-Path -LiteralPath $cargoPath) {
            $inWorkspacePackage = $false
            foreach ($line in Get-Content -LiteralPath $cargoPath) {
                $trimmed = $line.Trim()
                if ($trimmed -match '^\[(.+)\]$') {
                    $inWorkspacePackage = ($Matches[1].Trim() -eq 'workspace.package')
                    continue
                }
                if ($inWorkspacePackage -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
                    return $Matches[1].Trim()
                }
            }
        }
    }

    throw "Nao foi possivel determinar a versao do PromptLens a partir de '$BinaryPath' ou de Cargo.toml."
}

$source = (Resolve-Path $source).Path
$appVersion = Get-AppVersion -BinaryPath $source

$icoCandidates = @(
    (Join-Path $PSScriptRoot 'promptlens.ico'),
    (Join-Path $PSScriptRoot '..\assets\promptlens.ico'),
    (Join-Path $PSScriptRoot '..\promptlens.ico')
)
$icoSource = $icoCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1

Stop-Installed
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -LiteralPath $source -Destination $target -Force
if ($icoSource) {
    Copy-Item -LiteralPath (Resolve-Path $icoSource).Path -Destination $icoTarget -Force
}

# Copia script de desinstalacao proprio para dentro da pasta instalada
Copy-Item -LiteralPath $PSCommandPath -Destination $uninstaller -Force

$shell = New-Object -ComObject WScript.Shell
$iconLoc = if (Test-Path $icoTarget) { "$icoTarget,0" } else { "$target,0" }

if (-not $NoShortcut) {
    New-Item -ItemType Directory -Force -Path $StartMenuDir | Out-Null
    $link = $shell.CreateShortcut($startShortcut)
    $link.TargetPath = $target
    $link.WorkingDirectory = $InstallDir
    $link.IconLocation = $iconLoc
    $link.Description = 'PromptLens - melhora seus prompts com contexto real do projeto'
    $link.Save()
    Write-Host "Atalho Menu Iniciar: $startShortcut"
}

if (-not $NoDesktop -and $desktopDir -and (Test-Path $desktopDir)) {
    $dlink = $shell.CreateShortcut($desktopShortcut)
    $dlink.TargetPath = $target
    $dlink.WorkingDirectory = $InstallDir
    $dlink.IconLocation = $iconLoc
    $dlink.Description = 'PromptLens - melhora seus prompts com contexto real do projeto'
    $dlink.Save()
    Write-Host "Atalho Area de Trabalho: $desktopShortcut"
}

# Registra em Configuracoes > Aplicativos Instalados (Add/Remove Programs)
$sizeKb = [int][Math]::Ceiling((Get-Item $target).Length / 1KB)
New-Item -Path $uninstallRegKey -Force | Out-Null
Set-ItemProperty -Path $uninstallRegKey -Name 'DisplayName' -Value $appName
Set-ItemProperty -Path $uninstallRegKey -Name 'DisplayVersion' -Value $appVersion
Set-ItemProperty -Path $uninstallRegKey -Name 'Publisher' -Value 'PromptLens'
Set-ItemProperty -Path $uninstallRegKey -Name 'InstallLocation' -Value $InstallDir
Set-ItemProperty -Path $uninstallRegKey -Name 'DisplayIcon' -Value $(if (Test-Path $icoTarget) { $icoTarget } else { $target })
Set-ItemProperty -Path $uninstallRegKey -Name 'EstimatedSize' -Value $sizeKb -Type DWord
Set-ItemProperty -Path $uninstallRegKey -Name 'NoModify' -Value 1 -Type DWord
Set-ItemProperty -Path $uninstallRegKey -Name 'NoRepair' -Value 1 -Type DWord
Set-ItemProperty -Path $uninstallRegKey -Name 'UninstallString' -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$uninstaller`" -Uninstall"

# Registra App Paths (permite abrir via Win+R -> promptlens)
New-Item -Path $appPathsRegKey -Force | Out-Null
Set-ItemProperty -Path $appPathsRegKey -Name '(Default)' -Value $target
Set-ItemProperty -Path $appPathsRegKey -Name 'Path' -Value $InstallDir

if ($AutoStart) {
    New-Item -Path $runRegKey -Force | Out-Null
    Set-ItemProperty -Path $runRegKey -Name $appName -Value "`"$target`" --tray"
    Write-Host "Inicializacao automatica na bandeja ativada."
}

Write-Host "PromptLens $appVersion instalado com sucesso em $InstallDir"
