# PowerShell 5.1+ E2E Test Runner for phone_mirror.
# Pure 7-bit ASCII only.

param(
    [ValidateSet('1', '2', '3', '4', 'All')]
    [string]$Tier = 'All',

    [string]$Feature = '',

    [string]$Filter = '',

    [switch]$List,

    [switch]$RequirePlaywrightCli
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ($RequirePlaywrightCli) {
    $env:E2E_REQUIRE_PLAYWRIGHT_CLI = '1'
} else {
    $env:E2E_REQUIRE_PLAYWRIGHT_CLI = '0'
}

. (Join-Path $PSScriptRoot 'lib\TestHelpers.ps1')

$suitesDir = Join-Path $PSScriptRoot 'suites'
$suiteFiles = @(Get-ChildItem -LiteralPath $suitesDir -Filter '*.ps1' -File -ErrorAction SilentlyContinue | Sort-Object Name)
foreach ($suiteFile in $suiteFiles) {
    . $suiteFile.FullName
}

$normFeature = ''
if (-not [string]::IsNullOrWhiteSpace($Feature)) {
    $normFeature = Normalize-E2EFeatureCode -Feature $Feature
}

$selected = @($script:E2ERegisteredTests | Where-Object {
    $ok = $true
    if ($Tier -ne 'All') {
        $ok = $ok -and ($_.Tier -eq [int]$Tier)
    }
    if (-not [string]::IsNullOrWhiteSpace($normFeature)) {
        $ok = $ok -and ($_.Feature -ceq $normFeature)
    }
    if (-not [string]::IsNullOrWhiteSpace($Filter)) {
        $matched = $false
        try {
            $matched = ($_.Id -match $Filter) -or ($_.Feature -match $Filter) -or ($_.Name -match $Filter)
        } catch {
            $escaped = [regex]::Escape($Filter)
            $matched = ($_.Id -match $escaped) -or ($_.Feature -match $escaped) -or ($_.Name -match $escaped)
        }
        $ok = $ok -and $matched
    }
    $ok
} | Sort-Object Tier, Id)

if ($List) {
    foreach ($t in $selected) {
        Write-Host ("[{0}] [Tier {1}] [{2}] {3}" -f $t.Id, $t.Tier, $t.Feature, $t.Name)
    }
    Write-Host ("Total matching tests: {0}" -f $selected.Count)
    exit 0
}

if ($selected.Count -eq 0) {
    Write-Host "No E2E tests matched the specified criteria (Tier=$Tier, Feature='$Feature', Filter='$Filter')."
    exit 1
}

$tierStats = @{}
foreach ($n in 1..4) {
    $tierStats[$n] = @{ Executed = 0; Passed = 0; Failed = 0 }
}

$executed = 0
$passed = 0
$failed = 0

foreach ($t in $selected) {
    $executed++
    $tierStats[$t.Tier].Executed++
    Reset-E2EPerTestState

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        & $t.Action
        $sw.Stop()
        $passed++
        $tierStats[$t.Tier].Passed++
        Write-Host ("[PASS] {0} [Tier {1}] [{2}] {3} ({4} ms)" -f $t.Id, $t.Tier, $t.Feature, $t.Name, $sw.ElapsedMilliseconds)
    } catch {
        $sw.Stop()
        $failed++
        $tierStats[$t.Tier].Failed++
        $errMsg = $_.Exception.Message -replace "`r?`n", ' | '
        Write-Host ("[FAIL] {0} [Tier {1}] [{2}] {3} ({4} ms) :: {5}" -f $t.Id, $t.Tier, $t.Feature, $t.Name, $sw.ElapsedMilliseconds, $errMsg)
    } finally {
        Invoke-E2EPerTestCleanup
    }
}

Write-Host ""
Write-Host "=== E2E Summary ==="
foreach ($n in 1..4) {
    $st = $tierStats[$n]
    if ($st.Executed -gt 0) {
        Write-Host ("Tier {0}: Executed={1}, Passed={2}, Failed={3}" -f $n, $st.Executed, $st.Passed, $st.Failed)
    }
}
Write-Host ("TOTAL : Executed={0}, Passed={1}, Failed={2}" -f $executed, $passed, $failed)

if ($failed -eq 0 -and $executed -gt 0) {
    exit 0
}
exit 1
