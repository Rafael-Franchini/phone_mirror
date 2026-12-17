#Requires -Version 5.1
<#
.SYNOPSIS
    Baixa e prepara os binários oficiais do scrcpy para o instalador do PhoneMirror.

.DESCRIPTION
    O PhoneMirror não versiona .exe/.apk no Git. Este script obtém o pacote oficial
    Windows x64 do Genymobile/scrcpy em tempo de build, valida o SHA256 publicado
    na release e extrai scrcpy.exe, adb.exe, scrcpy-server e DLLs para staging\scrcpy.
    O instalador (installer.iss) empacota essa pasta em {app}\scrcpy.

.PARAMETER Version
    Versão do scrcpy sem o prefixo "v". Padrão: 5.0.1 (versão validada pelo projeto).

.PARAMETER Destination
    Pasta de destino. Padrão: <raiz do repositório>\staging\scrcpy.

.PARAMETER Force
    Baixa novamente mesmo que os binários já estejam presentes.

.EXAMPLE
    pwsh -File scripts/fetch-scrcpy.ps1

.EXAMPLE
    pwsh -File scripts/fetch-scrcpy.ps1 -Version 5.0.1 -Force
#>
[CmdletBinding()]
param(
    [string]$Version = '5.0.1',
    [string]$Destination = '',
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($Destination)) {
    $Destination = Join-Path $repoRoot 'staging\scrcpy'
} elseif (-not [System.IO.Path]::IsPathRooted($Destination)) {
    $Destination = Join-Path $repoRoot $Destination
}

$requiredFiles = @('scrcpy.exe', 'adb.exe', 'scrcpy-server')
$zipName = "scrcpy-win64-v$Version.zip"
$releaseBase = "https://github.com/Genymobile/scrcpy/releases/download/v$Version"
$zipUrl = "$releaseBase/$zipName"
$sumsUrl = "$releaseBase/SHA256SUMS.txt"

function Test-RequiredFiles {
    param([string]$Directory)
    foreach ($file in $requiredFiles) {
        if (-not (Test-Path -LiteralPath (Join-Path $Directory $file) -PathType Leaf)) {
            return $false
        }
    }
    return $true
}

if (-not $Force -and (Test-RequiredFiles -Directory $Destination)) {
    Write-Host "[fetch-scrcpy] Binários já presentes em $Destination (use -Force para baixar novamente)."
    exit 0
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("phonemirror-scrcpy-" + [Guid]::NewGuid().ToString('N'))
$zipPath = Join-Path $tempRoot $zipName
$sumsPath = Join-Path $tempRoot 'SHA256SUMS.txt'

try {
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
    Write-Host "[fetch-scrcpy] Baixando scrcpy v$Version de $zipUrl"
    Invoke-WebRequest -Uri $zipUrl -OutFile $zipPath -UseBasicParsing

    Write-Host "[fetch-scrcpy] Validando SHA256 publicado pela release oficial..."
    Invoke-WebRequest -Uri $sumsUrl -OutFile $sumsPath -UseBasicParsing
    $expected = $null
    foreach ($line in Get-Content -LiteralPath $sumsPath) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$' -and $Matches[2] -eq $zipName) {
            $expected = $Matches[1].ToLowerInvariant()
            break
        }
    }
    if (-not $expected) {
        throw "SHA256 de $zipName não encontrado em $sumsUrl."
    }
    $actual = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "SHA256 inválido para ${zipName}: esperado $expected, obtido $actual."
    }
    Write-Host "[fetch-scrcpy] SHA256 OK ($actual)."

    $extractDir = Join-Path $tempRoot 'extract'
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force

    $packageRoot = Get-ChildItem -LiteralPath $extractDir -Directory |
        Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'scrcpy.exe') -PathType Leaf } |
        Select-Object -First 1
    if (-not $packageRoot) {
        throw 'Pacote do scrcpy não contém scrcpy.exe no diretório raiz extraído.'
    }

    $missing = @($requiredFiles | Where-Object {
        -not (Test-Path -LiteralPath (Join-Path $packageRoot.FullName $_) -PathType Leaf)
    })
    if ($missing.Count -gt 0) {
        throw "Pacote do scrcpy incompleto. Arquivos ausentes: $($missing -join ', ')."
    }

    if (Test-Path -LiteralPath $Destination) {
        Remove-Item -LiteralPath $Destination -Recurse -Force
    }
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    Copy-Item -Path (Join-Path $packageRoot.FullName '*') -Destination $Destination -Recurse -Force

    if (-not (Test-RequiredFiles -Directory $Destination)) {
        throw "Falha ao preparar os binários em $Destination."
    }

    $adbVersion = (Get-Item -LiteralPath (Join-Path $Destination 'adb.exe')).VersionInfo.FileVersion
    Write-Host "[fetch-scrcpy] Pronto: $Destination"
    Write-Host "[fetch-scrcpy] scrcpy v$Version, adb $adbVersion, scrcpy-server e DLLs incluídos."
}
finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
