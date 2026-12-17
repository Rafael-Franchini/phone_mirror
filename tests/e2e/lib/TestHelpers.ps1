# Shared PowerShell 5.1+ E2E test helpers for phone_mirror.
# Pure 7-bit ASCII only.

Set-StrictMode -Version Latest

if (-not (Get-Variable -Name E2ERepoRoot -Scope Script -ErrorAction SilentlyContinue)) {
    $script:E2ERepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
}
if (-not (Get-Variable -Name E2ERegisteredTests -Scope Script -ErrorAction SilentlyContinue)) {
    $script:E2ERegisteredTests = New-Object System.Collections.ArrayList
}
if (-not (Get-Variable -Name E2ETestIdSet -Scope Script -ErrorAction SilentlyContinue)) {
    $script:E2ETestIdSet = New-Object System.Collections.Hashtable ([System.StringComparer]::OrdinalIgnoreCase)
}
if (-not (Get-Variable -Name E2ECurrentTempDirs -Scope Script -ErrorAction SilentlyContinue)) {
    $script:E2ECurrentTempDirs = New-Object System.Collections.ArrayList
}
if (-not (Get-Variable -Name E2ECurrentProcesses -Scope Script -ErrorAction SilentlyContinue)) {
    $script:E2ECurrentProcesses = New-Object System.Collections.ArrayList
}

$script:AdbHarnessState = 'Unbuilt'
$script:AdbHarnessExe = $null
$script:AdbHarnessError = $null

$script:PlayerHarnessState = 'Unbuilt'
$script:PlayerHarnessExe = $null
$script:PlayerHarnessError = $null

$script:FreshGuiState = 'Unbuilt'
$script:FreshGuiExe = $null
$script:FreshGuiError = $null

function Get-E2ERepoRoot {
    return $script:E2ERepoRoot
}

function Normalize-E2EFeatureCode {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Feature
    )
    $trimmed = $Feature.Trim()
    if ($trimmed -match '^[Ff]?(\d{1,2})$') {
        return ('F{0:D2}' -f [int]$Matches[1])
    }
    return $trimmed.ToUpperInvariant()
}

function Register-E2ETest {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Id,

        [Parameter(Mandatory = $true)]
        [ValidateSet(1, 2, 3, 4)]
        [int]$Tier,

        [Parameter(Mandatory = $true)]
        [string]$Feature,

        [Parameter(Mandatory = $true)]
        [string]$Name,

        [Parameter(Mandatory = $true)]
        [scriptblock]$Action
    )

    if ($script:E2ETestIdSet.ContainsKey($Id)) {
        throw "Duplicate E2E test Id registered: $Id"
    }
    $normFeature = Normalize-E2EFeatureCode -Feature $Feature
    $script:E2ETestIdSet[$Id] = $true
    $null = $script:E2ERegisteredTests.Add([PSCustomObject]@{
        Id      = $Id
        Tier    = $Tier
        Feature = $normFeature
        Name    = $Name
        Action  = $Action
    })
}

function Assert-True {
    param(
        [Parameter(Mandatory = $true)]
        [bool]$Condition,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    if (-not $Condition) {
        throw "Assertion failed (Assert-True): $Message"
    }
}

function Assert-Equal {
    param(
        [AllowNull()]
        $Actual,

        [AllowNull()]
        $Expected,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    $isEqual = $false
    if ($null -eq $Actual -and $null -eq $Expected) {
        $isEqual = $true
    } elseif ($null -eq $Actual -or $null -eq $Expected) {
        $isEqual = $false
    } elseif (($Actual -is [string]) -and ($Expected -is [string])) {
        $isEqual = ($Actual -ceq $Expected)
    } else {
        $isEqual = ($Actual -eq $Expected)
    }

    if (-not $isEqual) {
        $actStr = if ($null -eq $Actual) { '<null>' } else { [string]$Actual }
        $expStr = if ($null -eq $Expected) { '<null>' } else { [string]$Expected }
        throw "Assertion failed (Assert-Equal): $Message [Expected: '$expStr' | Actual: '$actStr']"
    }
}

function Assert-Contains {
    param(
        [AllowNull()]
        [AllowEmptyString()]
        [string]$Text,

        [Parameter(Mandatory = $true)]
        [AllowEmptyString()]
        [string]$Substring,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    $safeText = if ($null -eq $Text) { '' } else { $Text }
    if (-not $safeText.Contains($Substring)) {
        throw "Assertion failed (Assert-Contains): $Message [Missing substring: '$Substring']"
    }
}

function Assert-NotContains {
    param(
        [AllowNull()]
        [AllowEmptyString()]
        [string]$Text,

        [Parameter(Mandatory = $true)]
        [AllowEmptyString()]
        [string]$Substring,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    $safeText = if ($null -eq $Text) { '' } else { $Text }
    if ($safeText.Contains($Substring)) {
        throw "Assertion failed (Assert-NotContains): $Message [Unexpected substring: '$Substring']"
    }
}

function Assert-Match {
    param(
        [AllowNull()]
        [AllowEmptyString()]
        [string]$Text,

        [Parameter(Mandatory = $true)]
        [string]$Pattern,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    $safeText = if ($null -eq $Text) { '' } else { $Text }
    if ($safeText -notmatch $Pattern) {
        throw "Assertion failed (Assert-Match): $Message [Pattern: '$Pattern']"
    }
}

function Assert-NotMatch {
    param(
        [AllowNull()]
        [AllowEmptyString()]
        [string]$Text,

        [Parameter(Mandatory = $true)]
        [string]$Pattern,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    $safeText = if ($null -eq $Text) { '' } else { $Text }
    if ($safeText -match $Pattern) {
        throw "Assertion failed (Assert-NotMatch): $Message [Unexpected pattern match: '$Pattern']"
    }
}

function Assert-FileExists {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Assertion failed (Assert-FileExists): $Message [Missing file: '$Path']"
    }
}

function New-E2ETempDir {
    param(
        [string]$Prefix = 'test'
    )
    $cleanPrefix = ($Prefix -replace '[^A-Za-z0-9_-]', '_')
    $guidPart = ([guid]::NewGuid().ToString('N')).Substring(0, 8)
    $dirPath = Join-Path $env:TEMP ("pm_e2e_" + $cleanPrefix + "_" + $guidPart)
    $null = New-Item -ItemType Directory -Path $dirPath -Force
    $null = $script:E2ECurrentTempDirs.Add($dirPath)
    return $dirPath
}

function Remove-E2ETempDir {
    param(
        [AllowNull()]
        [string]$Path
    )
    if ([string]::IsNullOrWhiteSpace($Path)) {
        return
    }
    if (-not (Test-Path -LiteralPath $Path)) {
        return
    }
    for ($attempt = 1; $attempt -le 4; $attempt++) {
        try {
            Remove-Item -LiteralPath $Path -Recurse -Force -ErrorAction Stop
            return
        } catch {
            if ($attempt -eq 4) {
                throw
            }
            Start-Sleep -Milliseconds 75
        }
    }
}

function Register-E2ETrackedProcess {
    param(
        [Parameter(Mandatory = $true)]
        [System.Diagnostics.Process]$Process
    )
    $null = $script:E2ECurrentProcesses.Add($Process)
}

function Stop-E2EProcessTree {
    param(
        [AllowNull()]
        [System.Diagnostics.Process]$Process
    )
    if ($null -eq $Process) {
        return
    }
    try {
        if (-not $Process.HasExited) {
            $procPid = [string]$Process.Id
            $null = Invoke-NativeCommand -FilePath 'taskkill.exe' -Arguments @('/F', '/T', '/PID', $procPid) -TimeoutSeconds 5
            $null = $Process.WaitForExit(3000)
        }
    } catch {
        try {
            if (-not $Process.HasExited) {
                $Process.Kill()
                $null = $Process.WaitForExit(2000)
            }
        } catch {
        }
    } finally {
        try {
            $Process.Dispose()
        } catch {
        }
    }
}

function Reset-E2EPerTestState {
    $script:E2ECurrentTempDirs.Clear()
    $script:E2ECurrentProcesses.Clear()
}

function Invoke-E2EPerTestCleanup {
    foreach ($p in @($script:E2ECurrentProcesses)) {
        Stop-E2EProcessTree -Process $p
    }
    $script:E2ECurrentProcesses.Clear()

    foreach ($d in @($script:E2ECurrentTempDirs)) {
        try {
            Remove-E2ETempDir -Path $d
        } catch {
            Write-Warning ("Cleanup warning for temp dir '{0}': {1}" -f $d, $_.Exception.Message)
        }
    }
    $script:E2ECurrentTempDirs.Clear()
}

function ConvertTo-ProcessArgumentString {
    param(
        [AllowEmptyCollection()]
        [AllowEmptyString()]
        [string[]]$Arguments = @()
    )
    if ($null -eq $Arguments -or $Arguments.Count -eq 0) {
        return ''
    }
    $encoded = New-Object System.Collections.ArrayList
    foreach ($arg in $Arguments) {
        if ($null -eq $arg -or $arg.Length -eq 0) {
            $null = $encoded.Add('""')
            continue
        }
        if ($arg -notmatch '[\s"]') {
            $null = $encoded.Add($arg)
            continue
        }
        $sb = New-Object System.Text.StringBuilder
        $null = $sb.Append('"')
        $backslashes = 0
        for ($i = 0; $i -lt $arg.Length; $i++) {
            $ch = $arg[$i]
            if ($ch -eq '\') {
                $backslashes++
            } elseif ($ch -eq '"') {
                if ($backslashes -gt 0) {
                    $null = $sb.Append('\', $backslashes * 2)
                    $backslashes = 0
                }
                $null = $sb.Append('\"')
            } else {
                if ($backslashes -gt 0) {
                    $null = $sb.Append('\', $backslashes)
                    $backslashes = 0
                }
                $null = $sb.Append($ch)
            }
        }
        if ($backslashes -gt 0) {
            $null = $sb.Append('\', $backslashes * 2)
        }
        $null = $sb.Append('"')
        $null = $encoded.Add($sb.ToString())
    }
    return ($encoded -join ' ')
}

function Invoke-NativeCommand {
    param(
        [Parameter(Mandatory = $true)]
        [string]$FilePath,

        [AllowEmptyCollection()]
        [AllowEmptyString()]
        [string[]]$Arguments = @(),

        [string]$WorkingDirectory = '',

        [AllowNull()]
        [hashtable]$Environment = $null,

        [int]$TimeoutSeconds = 120
    )

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments $Arguments
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    if (-not [string]::IsNullOrWhiteSpace($WorkingDirectory)) {
        $psi.WorkingDirectory = $WorkingDirectory
    } else {
        $psi.WorkingDirectory = $script:E2ERepoRoot
    }

    if ($null -ne $Environment) {
        foreach ($key in $Environment.Keys) {
            $val = $Environment[$key]
            if ($null -eq $val) {
                if ($psi.EnvironmentVariables.ContainsKey($key)) {
                    $psi.EnvironmentVariables.Remove($key)
                }
            } else {
                $psi.EnvironmentVariables[$key] = [string]$val
            }
        }
    }

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi

    if (-not $proc.Start()) {
        $proc.Dispose()
        throw "Failed to start process: $FilePath"
    }

    try {
        try {
            $proc.StandardInput.Close()
        } catch {
        }

        $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
        $stderrTask = $proc.StandardError.ReadToEndAsync()

        $timeoutMs = if ($TimeoutSeconds -le 0) { -1 } else { $TimeoutSeconds * 1000 }
        $exited = $proc.WaitForExit($timeoutMs)
        $timedOut = $false

        if (-not $exited) {
            $timedOut = $true
            try {
                $killPsi = New-Object System.Diagnostics.ProcessStartInfo
                $killPsi.FileName = 'taskkill.exe'
                $killPsi.Arguments = "/F /T /PID $($proc.Id)"
                $killPsi.UseShellExecute = $false
                $killPsi.CreateNoWindow = $true
                $kp = [System.Diagnostics.Process]::Start($killPsi)
                if ($null -ne $kp) {
                    $null = $kp.WaitForExit(3000)
                    $kp.Dispose()
                }
            } catch {
                try { $proc.Kill() } catch {}
            }
            $null = $proc.WaitForExit(3000)
        } else {
            # Ensure async stream readers flush after WaitForExit(timeout)
            $proc.WaitForExit()
        }

        $stdout = ''
        $stderr = ''
        try {
            if ($stdoutTask.Wait(3000)) {
                $stdout = $stdoutTask.Result
            }
        } catch {
        }
        try {
            if ($stderrTask.Wait(3000)) {
                $stderr = $stderrTask.Result
            }
        } catch {
        }

        $exitCode = if ($timedOut) { -1 } else { [int]$proc.ExitCode }

        return @{
            ExitCode = $exitCode
            Stdout   = $stdout
            Stderr   = $stderr
            TimedOut = $timedOut
        }
    } finally {
        $proc.Dispose()
    }
}

function Start-NativeProcess {
    param(
        [Parameter(Mandatory = $true)]
        [string]$FilePath,

        [AllowEmptyCollection()]
        [AllowEmptyString()]
        [string[]]$Arguments = @(),

        [string]$WorkingDirectory = '',

        [AllowNull()]
        [hashtable]$Environment = $null
    )

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments $Arguments
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $false
    if (-not [string]::IsNullOrWhiteSpace($WorkingDirectory)) {
        $psi.WorkingDirectory = $WorkingDirectory
    }

    if ($null -ne $Environment) {
        foreach ($key in $Environment.Keys) {
            $val = $Environment[$key]
            if ($null -eq $val) {
                if ($psi.EnvironmentVariables.ContainsKey($key)) {
                    $psi.EnvironmentVariables.Remove($key)
                }
            } else {
                $psi.EnvironmentVariables[$key] = [string]$val
            }
        }
    }

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    if (-not $proc.Start()) {
        $proc.Dispose()
        throw "Failed to launch process: $FilePath"
    }
    Register-E2ETrackedProcess -Process $proc
    return $proc
}

function Get-IsolatedEnv {
    param(
        [AllowNull()]
        [hashtable]$Overrides = $null
    )

    $envMap = New-Object System.Collections.Hashtable ([System.StringComparer]::OrdinalIgnoreCase)

    $rawPath = [System.Environment]::GetEnvironmentVariable('PATH')
    if ($null -eq $rawPath) { $rawPath = '' }
    $keptPath = New-Object System.Collections.ArrayList
    foreach ($entry in ($rawPath -split ';')) {
        if ([string]::IsNullOrWhiteSpace($entry)) { continue }
        if ($entry -match 'WinGet\\Packages' -or
            $entry -match 'Genymobile\.scrcpy' -or
            $entry -match 'Android\\Sdk' -or
            $entry -match 'platform-tools') {
            continue
        }
        $null = $keptPath.Add($entry)
    }

    $envMap['PATH'] = ($keptPath -join ';')
    $envMap['ADB_PATH'] = $null
    $envMap['SCRCPY_PATH'] = $null
    $envMap['ANDROID_HOME'] = $null
    $envMap['ANDROID_SDK_ROOT'] = $null
    $envMap['LOCALAPPDATA'] = $null

    if ($null -ne $Overrides) {
        foreach ($k in $Overrides.Keys) {
            $envMap[$k] = $Overrides[$k]
        }
    }

    return $envMap
}

function Set-AndroidBuildEnv {
    $defaultJbr = 'C:\Program Files\Android\Android Studio\jbr'
    if ([string]::IsNullOrWhiteSpace($env:JAVA_HOME) -and (Test-Path -LiteralPath $defaultJbr -PathType Container)) {
        $env:JAVA_HOME = $defaultJbr
    }
    $defaultSdk = 'C:\Users\rafae\AppData\Local\Android\Sdk'
    if ([string]::IsNullOrWhiteSpace($env:ANDROID_HOME) -and (Test-Path -LiteralPath $defaultSdk -PathType Container)) {
        $env:ANDROID_HOME = $defaultSdk
    }
}

function Find-ISCCPath {
    $cmd = Get-Command -Name 'ISCC.exe' -ErrorAction SilentlyContinue
    if ($null -ne $cmd -and (Test-Path -LiteralPath $cmd.Source -PathType Leaf)) {
        return $cmd.Source
    }
    $candidates = @(
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe'
    )
    foreach ($p in $candidates) {
        if (Test-Path -LiteralPath $p -PathType Leaf) {
            return $p
        }
    }
    $regPaths = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1'
    )
    foreach ($rp in $regPaths) {
        if (Test-Path $rp) {
            $props = Get-ItemProperty -Path $rp -ErrorAction SilentlyContinue
            if ($null -ne $props -and -not [string]::IsNullOrWhiteSpace($props.InstallLocation)) {
                $exe = Join-Path $props.InstallLocation 'ISCC.exe'
                if (Test-Path -LiteralPath $exe -PathType Leaf) {
                    return $exe
                }
            }
        }
    }
    return $null
}

function New-MockExecutable {
    param(
        [Parameter(Mandatory = $true)]
        [string]$OutPath,

        [Parameter(Mandatory = $true)]
        [string]$CSharpSource
    )

    $outDir = Split-Path -Path $OutPath -Parent
    if (-not [string]::IsNullOrWhiteSpace($outDir) -and -not (Test-Path -LiteralPath $outDir)) {
        $null = New-Item -ItemType Directory -Path $outDir -Force
    }

    $srcPath = Join-Path $env:TEMP ("pm_mock_" + ([guid]::NewGuid().ToString('N')).Substring(0, 8) + ".cs")
    try {
        [System.IO.File]::WriteAllText($srcPath, $CSharpSource, (New-Object System.Text.UTF8Encoding($false)))
        $cscCandidates = @(
            'C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe',
            'C:\Windows\Microsoft.NET\Framework\v4.0.30319\csc.exe'
        )
        $cscPath = $null
        foreach ($cand in $cscCandidates) {
            if (Test-Path -LiteralPath $cand -PathType Leaf) {
                $cscPath = $cand
                break
            }
        }

        if ($null -ne $cscPath) {
            $res = Invoke-NativeCommand -FilePath $cscPath -Arguments @('/nologo', '/optimize', "/out:$OutPath", $srcPath) -TimeoutSeconds 30
            if ($res.ExitCode -ne 0) {
                throw "csc.exe failed to compile '$OutPath' (exit $($res.ExitCode)): $($res.Stdout)`n$($res.Stderr)"
            }
        } else {
            Add-Type -TypeDefinition $CSharpSource -OutputAssembly $OutPath -OutputType ConsoleApplication
        }
    } finally {
        if (Test-Path -LiteralPath $srcPath) {
            Remove-Item -LiteralPath $srcPath -Force -ErrorAction SilentlyContinue
        }
    }

    Assert-FileExists -Path $OutPath -Message "Mock executable must exist after compilation"
    return $OutPath
}

function Get-HmacSha256Hex {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Key,

        [Parameter(Mandatory = $true)]
        [string]$Message
    )
    $keyBytes = [System.Text.Encoding]::UTF8.GetBytes($Key)
    $msgBytes = [System.Text.Encoding]::UTF8.GetBytes($Message)
    $hmac = New-Object System.Security.Cryptography.HMACSHA256 (,$keyBytes)
    try {
        $hash = $hmac.ComputeHash($msgBytes)
        $sb = New-Object System.Text.StringBuilder ($hash.Length * 2)
        foreach ($b in $hash) {
            $null = $sb.AppendFormat('{0:x2}', $b)
        }
        return $sb.ToString()
    } finally {
        $hmac.Dispose()
    }
}

function Invoke-CargoBuildCached {
    param(
        [Parameter(Mandatory = $true)]
        [string]$ManifestPath,

        [Parameter(Mandatory = $true)]
        [string]$TargetDir,

        [string[]]$ExtraArgs = @()
    )

    $baseArgs = @('build', '--manifest-path', $ManifestPath, '--target-dir', $TargetDir) + $ExtraArgs
    $offlineRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments ($baseArgs + @('--offline')) -WorkingDirectory $script:E2ERepoRoot -TimeoutSeconds 300
    if ($offlineRes.ExitCode -eq 0) {
        return $offlineRes
    }

    # Retry without --offline in case Cargo lock/cache needs online fetch; if offline errors are compile errors, still surfaces them cleanly.
    if ($offlineRes.Stderr -match 'no matching package' -or $offlineRes.Stderr -match 'offline') {
        $onlineRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments $baseArgs -WorkingDirectory $script:E2ERepoRoot -TimeoutSeconds 300
        return $onlineRes
    }
    return $offlineRes
}

function Get-RustAdbHarnessExe {
    if ($script:AdbHarnessState -eq 'Ready') {
        return $script:AdbHarnessExe
    }
    if ($script:AdbHarnessState -eq 'BuildFailed') {
        throw $script:AdbHarnessError
    }

    $manifest = Join-Path $script:E2ERepoRoot 'tests\e2e\rust_adb_harness\Cargo.toml'
    $targetDir = Join-Path $env:TEMP 'phone_mirror_e2e_adb_target'
    $res = Invoke-CargoBuildCached -ManifestPath $manifest -TargetDir $targetDir
    if ($res.ExitCode -ne 0) {
        $lines = @($res.Stderr -split "`r?`n" | Select-Object -Last 25) -join "`n"
        $script:AdbHarnessState = 'BuildFailed'
        $script:AdbHarnessError = "rust_adb_harness failed to compile (exit $($res.ExitCode)):`n$lines"
        throw $script:AdbHarnessError
    }

    $exePath = Join-Path $targetDir 'debug\rust_adb_harness.exe'
    Assert-FileExists -Path $exePath -Message "rust_adb_harness.exe must exist after cargo build"
    $script:AdbHarnessState = 'Ready'
    $script:AdbHarnessExe = $exePath
    return $exePath
}

function Invoke-AdbHarness {
    param(
        [Parameter(Mandatory = $true)]
        [AllowEmptyString()]
        [string[]]$Arguments,

        [AllowNull()]
        [hashtable]$Environment = $null,

        [int]$TimeoutSeconds = 30
    )
    $exe = Get-RustAdbHarnessExe
    return Invoke-NativeCommand -FilePath $exe -Arguments $Arguments -Environment $Environment -TimeoutSeconds $TimeoutSeconds
}

function Get-RustPlayerHarnessExe {
    if ($script:PlayerHarnessState -eq 'Ready') {
        return $script:PlayerHarnessExe
    }
    if ($script:PlayerHarnessState -eq 'BuildFailed') {
        throw $script:PlayerHarnessError
    }

    $manifest = Join-Path $script:E2ERepoRoot 'tests\e2e\rust_player_harness\Cargo.toml'
    $targetDir = Join-Path $env:TEMP 'phone_mirror_e2e_player_target'
    $res = Invoke-CargoBuildCached -ManifestPath $manifest -TargetDir $targetDir
    if ($res.ExitCode -ne 0) {
        $lines = @($res.Stderr -split "`r?`n" | Select-Object -Last 25) -join "`n"
        $script:PlayerHarnessState = 'BuildFailed'
        $script:PlayerHarnessError = "[M3 API missing] rust_player_harness failed to compile (exit $($res.ExitCode)):`n$lines"
        throw $script:PlayerHarnessError
    }

    $exePath = Join-Path $targetDir 'debug\rust_player_harness.exe'
    Assert-FileExists -Path $exePath -Message "rust_player_harness.exe must exist after cargo build"
    $script:PlayerHarnessState = 'Ready'
    $script:PlayerHarnessExe = $exePath
    return $exePath
}

function Invoke-PlayerHarness {
    param(
        [Parameter(Mandatory = $true)]
        [AllowEmptyString()]
        [string[]]$Arguments,

        [AllowNull()]
        [hashtable]$Environment = $null,

        [int]$TimeoutSeconds = 30
    )
    $exe = Get-RustPlayerHarnessExe
    return Invoke-NativeCommand -FilePath $exe -Arguments $Arguments -Environment $Environment -TimeoutSeconds $TimeoutSeconds
}

function Get-FreshGuiExe {
    if ($script:FreshGuiState -eq 'Ready') {
        return $script:FreshGuiExe
    }
    if ($script:FreshGuiState -eq 'BuildFailed') {
        throw $script:FreshGuiError
    }

    $manifest = Join-Path $script:E2ERepoRoot 'Cargo.toml'
    $targetDir = Join-Path $env:TEMP 'phone_mirror_e2e_player_target'
    $res = Invoke-CargoBuildCached -ManifestPath $manifest -TargetDir $targetDir -ExtraArgs @('--release', '-p', 'phone_mirror_player', '--bin', 'phone_mirror_gui')
    if ($res.ExitCode -ne 0) {
        $lines = @($res.Stderr -split "`r?`n" | Select-Object -First 25) -join "`n"
        $script:FreshGuiState = 'BuildFailed'
        $script:FreshGuiError = "phone_mirror_gui.exe failed to build (exit $($res.ExitCode)):`n$lines"
        throw $script:FreshGuiError
    }

    $exePath = Join-Path $targetDir 'release\phone_mirror_gui.exe'
    Assert-FileExists -Path $exePath -Message "Fresh release phone_mirror_gui.exe must exist"
    $script:FreshGuiState = 'Ready'
    $script:FreshGuiExe = $exePath
    return $exePath
}
