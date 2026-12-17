# Tier 1 (Happy-Path / Core Requirement Verification) E2E Tests for F04-F11.
# Pure 7-bit ASCII only.

Set-StrictMode -Version Latest

# --- F04: ADB Binary Resolution & Non-Fatal Init ---

Register-E2ETest -Id 'T1-F04-01' -Tier 1 -Feature 'F04' -Name 'ADB_PATH env override resolves first' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 'f04_01'
    $exeDir = Join-Path $tmp 'app'
    $envDir = Join-Path $tmp 'env_adb'
    $pathDir = Join-Path $tmp 'path_adb'
    $null = New-Item -ItemType Directory -Path $exeDir, $envDir, $pathDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force
    $expectedAdb = Join-Path $envDir 'adb.exe'
    [System.IO.File]::WriteAllText($expectedAdb, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $exeDir 'adb.exe'), 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'adb.exe'), 'dummy')

    $isoEnv = Get-IsolatedEnv -Overrides @{
        ADB_PATH = $expectedAdb
        PATH     = $pathDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "resolve-adb-new should exit 0 when ADB_PATH exists"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("OK|" + $expectedAdb) -Message "ADB_PATH should take highest priority"
}

Register-E2ETest -Id 'T1-F04-02' -Tier 1 -Feature 'F04' -Name 'Bundled exe_dir\adb.exe resolves before WinGet and PATH' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 'f04_02'
    $exeDir = Join-Path $tmp 'app'
    $localApp = Join-Path $tmp 'localapp'
    $wingetPkg = Join-Path $localApp 'Microsoft\WinGet\Packages\Genymobile.scrcpy_test\v1'
    $pathDir = Join-Path $tmp 'path_adb'
    $null = New-Item -ItemType Directory -Path $exeDir, $wingetPkg, $pathDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force
    $expectedAdb = Join-Path $exeDir 'adb.exe'
    [System.IO.File]::WriteAllText($expectedAdb, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $wingetPkg 'adb.exe'), 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'adb.exe'), 'dummy')

    $isoEnv = Get-IsolatedEnv -Overrides @{
        LOCALAPPDATA = $localApp
        PATH         = $pathDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "resolve-adb-new should exit 0 when exe_dir\adb.exe exists"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("OK|" + $expectedAdb) -Message "exe_dir\adb.exe must beat WinGet and PATH"
}

Register-E2ETest -Id 'T1-F04-03' -Tier 1 -Feature 'F04' -Name 'Bundled exe_dir\scrcpy\adb.exe resolves before WinGet and PATH' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 'f04_03'
    $exeDir = Join-Path $tmp 'app'
    $scrcpySub = Join-Path $exeDir 'scrcpy'
    $localApp = Join-Path $tmp 'localapp'
    $wingetPkg = Join-Path $localApp 'Microsoft\WinGet\Packages\Genymobile.scrcpy_test\v1'
    $pathDir = Join-Path $tmp 'path_adb'
    $null = New-Item -ItemType Directory -Path $exeDir, $scrcpySub, $wingetPkg, $pathDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force
    $expectedAdb = Join-Path $scrcpySub 'adb.exe'
    [System.IO.File]::WriteAllText($expectedAdb, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $wingetPkg 'adb.exe'), 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'adb.exe'), 'dummy')

    $isoEnv = Get-IsolatedEnv -Overrides @{
        LOCALAPPDATA = $localApp
        PATH         = $pathDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "resolve-adb-new should exit 0 when exe_dir\scrcpy\adb.exe exists"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("OK|" + $expectedAdb) -Message "exe_dir\scrcpy\adb.exe must beat WinGet and PATH"
}

Register-E2ETest -Id 'T1-F04-04' -Tier 1 -Feature 'F04' -Name 'WinGet Genymobile.scrcpy fallback resolves before PATH' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 'f04_04'
    $exeDir = Join-Path $tmp 'app'
    $localApp = Join-Path $tmp 'localapp'
    $wingetPkg = Join-Path $localApp 'Microsoft\WinGet\Packages\Genymobile.scrcpy_abc\scrcpy-win64-v9.9.9'
    $pathDir = Join-Path $tmp 'path_adb'
    $null = New-Item -ItemType Directory -Path $exeDir, $wingetPkg, $pathDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force
    $expectedAdb = Join-Path $wingetPkg 'adb.exe'
    [System.IO.File]::WriteAllText($expectedAdb, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'adb.exe'), 'dummy')

    $isoEnv = Get-IsolatedEnv -Overrides @{
        LOCALAPPDATA = $localApp
        PATH         = $pathDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "resolve-adb-new should exit 0 with WinGet adb.exe"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("OK|" + $expectedAdb) -Message "WinGet Genymobile.scrcpy adb.exe should resolve before PATH"
}

Register-E2ETest -Id 'T1-F04-05' -Tier 1 -Feature 'F04' -Name 'Android SDK and PATH fallbacks resolve and adb unit tests pass' -Action {
    $tmp = New-E2ETempDir -Prefix 'f04_05'
    $emptyExe = Join-Path $tmp 'exe'
    $emptyWinget = Join-Path $tmp 'winget'
    $sdkRoot = Join-Path $tmp 'sdk'
    $sdkPlatform = Join-Path $sdkRoot 'platform-tools'
    $pathDir = Join-Path $tmp 'path'
    $null = New-Item -ItemType Directory -Path $emptyExe, $emptyWinget, $sdkPlatform, $pathDir -Force

    $sdkAdb = Join-Path $sdkPlatform 'adb.exe'
    $pathAdb = Join-Path $pathDir 'adb.exe'
    [System.IO.File]::WriteAllText($sdkAdb, 'dummy')
    [System.IO.File]::WriteAllText($pathAdb, 'dummy')

    $resSdk = Invoke-AdbHarness -Arguments @('resolve-adb-with', '--exe-dir', $emptyExe, '--winget-root', $emptyWinget, '--sdk-dirs', $sdkRoot, '--path-dirs', $pathDir)
    Assert-Equal -Actual $resSdk.ExitCode -Expected 0 -Message "SDK adb.exe should resolve"
    Assert-Equal -Actual ($resSdk.Stdout.Trim()) -Expected ("OK|" + $sdkAdb) -Message "Android SDK platform-tools should beat PATH"

    $emptySdk = Join-Path $tmp 'empty_sdk'
    $null = New-Item -ItemType Directory -Path $emptySdk -Force
    $resPath = Invoke-AdbHarness -Arguments @('resolve-adb-with', '--exe-dir', $emptyExe, '--winget-root', $emptyWinget, '--sdk-dirs', $emptySdk, '--path-dirs', $pathDir)
    Assert-Equal -Actual $resPath.ExitCode -Expected 0 -Message "PATH adb.exe should resolve alone"
    Assert-Equal -Actual ($resPath.Stdout.Trim()) -Expected ("OK|" + $pathAdb) -Message "PATH fallback should resolve adb.exe"

    $adbTarget = Join-Path $env:TEMP 'phone_mirror_e2e_adb_target'
    $cargoRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('test', '-p', 'phone_mirror_adb', '--offline', '--target-dir', $adbTarget) -TimeoutSeconds 180
    Assert-Equal -Actual $cargoRes.ExitCode -Expected 0 -Message ("cargo test -p phone_mirror_adb failed: " + $cargoRes.Stderr)
    Assert-Contains -Text $cargoRes.Stdout -Substring '0 failed' -Message "All phone_mirror_adb tests must pass"
}

# --- F05: ADB Wi-Fi Pairing (adb pair) ---

Register-E2ETest -Id 'T1-F05-01' -Tier 1 -Feature 'F05' -Name 'AdbClient::pair invokes adb pair ip:port code' -Action {
    $tmp = New-E2ETempDir -Prefix 'f05_01'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $logFile = Join-Path $tmp 'adb_args.log'
    $cs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string log = Environment.GetEnvironmentVariable("MOCK_ADB_LOG");
        if (!string.IsNullOrEmpty(log)) {
            File.WriteAllText(log, string.Join("|", args));
        }
        Console.WriteLine("Successfully paired to 192.168.1.50:37123");
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '192.168.1.50:37123', '--code', '482910') -Environment @{ MOCK_ADB_LOG = $logFile }
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("pair should succeed: " + $res.Stdout + " " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'OK|Successfully paired' -Message "pair stdout should report OK"
    Assert-FileExists -Path $logFile -Message "Mock adb.exe must be invoked"
    Assert-Equal -Actual ([System.IO.File]::ReadAllText($logFile).Trim()) -Expected 'pair|192.168.1.50:37123|482910' -Message "Exact argv must be passed to adb.exe"
}

Register-E2ETest -Id 'T1-F05-02' -Tier 1 -Feature 'F05' -Name 'AdbClient::pair trims whitespace around ip:port and code' -Action {
    $tmp = New-E2ETempDir -Prefix 'f05_02'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $logFile = Join-Path $tmp 'adb_args.log'
    $cs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string log = Environment.GetEnvironmentVariable("MOCK_ADB_LOG");
        if (!string.IsNullOrEmpty(log)) {
            File.WriteAllText(log, string.Join("|", args));
        }
        Console.WriteLine("Successfully paired to 192.168.1.50:37123");
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', ' 192.168.1.50:37123 ', '--code', ' 482910 ') -Environment @{ MOCK_ADB_LOG = $logFile }
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "pair with surrounding whitespace should succeed"
    Assert-Equal -Actual ([System.IO.File]::ReadAllText($logFile).Trim()) -Expected 'pair|192.168.1.50:37123|482910' -Message "Whitespace must be trimmed before invoking adb"
}

Register-E2ETest -Id 'T1-F05-03' -Tier 1 -Feature 'F05' -Name 'AdbClient::pair preserves leading zeros and high ephemeral ports' -Action {
    $tmp = New-E2ETempDir -Prefix 'f05_03'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $logFile = Join-Path $tmp 'adb_args.log'
    $cs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string log = Environment.GetEnvironmentVariable("MOCK_ADB_LOG");
        if (!string.IsNullOrEmpty(log)) {
            File.WriteAllText(log, string.Join("|", args));
        }
        Console.WriteLine("Successfully paired to 10.0.0.15:44555");
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '10.0.0.15:44555', '--code', '000123') -Environment @{ MOCK_ADB_LOG = $logFile }
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "pair with leading-zero code should succeed"
    Assert-Equal -Actual ([System.IO.File]::ReadAllText($logFile).Trim()) -Expected 'pair|10.0.0.15:44555|000123' -Message "Leading zeros in pairing code must be preserved"
}

Register-E2ETest -Id 'T1-F05-04' -Tier 1 -Feature 'F05' -Name 'AdbClient::pair preserves trimmed stdout confirmation message' -Action {
    $tmp = New-E2ETempDir -Prefix 'f05_04'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $cs = @'
using System;
public class Program {
    public static int Main(string[] args) {
        Console.WriteLine("  Successfully paired to 192.168.1.50:37123 [guid=adb-xyz]  ");
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '192.168.1.50:37123', '--code', '482910')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "pair should succeed"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected 'OK|Successfully paired to 192.168.1.50:37123 [guid=adb-xyz]' -Message "Full trimmed stdout confirmation must be preserved"
}

Register-E2ETest -Id 'T1-F05-05' -Tier 1 -Feature 'F05' -Name 'phone_mirror_adb unit tests for pair pass' -Action {
    $adbTarget = Join-Path $env:TEMP 'phone_mirror_e2e_adb_target'
    $res = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('test', '-p', 'phone_mirror_adb', '--offline', '--target-dir', $adbTarget, 'pair') -TimeoutSeconds 180
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("cargo test pair failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring '0 failed' -Message "pair unit tests must pass"
    Assert-NotContains -Text $res.Stdout -Substring 'running 0 tests' -Message "pair filter must execute at least 1 test"
}

# --- F06: Rust Authenticated LAN UDP Protocol ---

Register-E2ETest -Id 'T1-F06-01' -Tier 1 -Feature 'F06' -Name 'hmac_sha256_hex matches RFC 4231 and .NET HMACSHA256' -Action {
    $res1 = Invoke-AdbHarness -Arguments @('hmac', '--key', 'Jefe', '--msg', 'what do ya want for nothing?')
    Assert-Equal -Actual $res1.ExitCode -Expected 0 -Message "hmac subcommand must exit 0"
    Assert-Equal -Actual ($res1.Stdout.Trim()) -Expected '5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843' -Message "RFC 4231 Case 2 digest mismatch"

    $msg = 'REQ|MyPC|0123456789abcdef0123456789abcdef|fedcba9876543210fedcba9876543210'
    $expected = Get-HmacSha256Hex -Key '482910' -Message $msg
    $res2 = Invoke-AdbHarness -Arguments @('hmac', '--key', '482910', '--msg', $msg)
    Assert-Equal -Actual $res2.ExitCode -Expected 0 -Message "hmac PIN subcommand must exit 0"
    Assert-Equal -Actual ($res2.Stdout.Trim()) -Expected $expected -Message "HMAC output must match .NET HMACSHA256"
}

Register-E2ETest -Id 'T1-F06-02' -Tier 1 -Feature 'F06' -Name 'constant_time_eq returns true on equal slices and false on mismatch' -Action {
    $a = '5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843'
    $b = '5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3844'

    $rEq = Invoke-AdbHarness -Arguments @('const-eq', '--a', $a, '--b', $a)
    Assert-Equal -Actual $rEq.ExitCode -Expected 0 -Message "const-eq equal must exit 0"
    Assert-Equal -Actual ($rEq.Stdout.Trim()) -Expected 'true' -Message "Identical strings must return true"

    $rNe = Invoke-AdbHarness -Arguments @('const-eq', '--a', $a, '--b', $b)
    Assert-Equal -Actual $rNe.ExitCode -Expected 0 -Message "const-eq mismatch must exit 0"
    Assert-Equal -Actual ($rNe.Stdout.Trim()) -Expected 'false' -Message "1-char mismatch must return false"
}

Register-E2ETest -Id 'T1-F06-03' -Tier 1 -Feature 'F06' -Name 'request_stream_authorization_with_pin succeeds on signed loopback ACCEPT' -Action {
    $harness = Get-RustAdbHarnessExe
    $ep = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)
    $udp = New-Object System.Net.Sockets.UdpClient ($ep)
    $proc = $null
    try {
        $port = ([System.Net.IPEndPoint]$udp.Client.LocalEndPoint).Port
        $udp.Client.ReceiveTimeout = 4000

        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $harness
        $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments @('auth-request', '--target', "127.0.0.1:$port", '--pin', '482910', '--timeout-ms', '4000')
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        Register-E2ETrackedProcess -Process $proc

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udp.Receive([ref]$remote)
        $pkt = [System.Text.Encoding]::UTF8.GetString($bytes)
        $parts = $pkt -split '\|'
        Assert-Equal -Actual $parts.Count -Expected 5 -Message "REQ packet must have 5 pipe-delimited fields: $pkt"
        Assert-Equal -Actual $parts[0] -Expected 'PHONEMIRROR_REQUEST_STREAM' -Message "Packet header mismatch"
        $pcName = $parts[1]
        $nonce = $parts[2]
        $tok = $parts[3]
        $sig = $parts[4]
        Assert-Match -Text $nonce -Pattern '^[0-9a-f]{32}$' -Message "Nonce must be 32 lowercase hex chars"
        Assert-Match -Text $tok -Pattern '^[0-9a-f]{32}$' -Message "Session token must be 32 lowercase hex chars"
        $expectedSig = Get-HmacSha256Hex -Key '482910' -Message ("REQ|{0}|{1}|{2}" -f $pcName, $nonce, $tok)
        Assert-Equal -Actual $sig -Expected $expectedSig -Message "REQ HMAC signature must verify"

        $respSig = Get-HmacSha256Hex -Key '482910' -Message ("ACCEPT|{0}|{1}" -f $nonce, $tok)
        $reply = "PHONEMIRROR_ACCEPT|{0}|{1}" -f $nonce, $respSig
        $replyBytes = [System.Text.Encoding]::UTF8.GetBytes($reply)
        $null = $udp.Send($replyBytes, $replyBytes.Length, $remote)

        Assert-True -Condition $proc.WaitForExit(5000) -Message "auth-request should exit promptly after ACCEPT"
        $stdout = $proc.StandardOutput.ReadToEnd().Trim()
        Assert-Equal -Actual $proc.ExitCode -Expected 0 -Message ("auth-request failed: " + $stdout)
        Assert-Match -Text $stdout -Pattern '^OK\|127\.0\.0\.1\|482910\|[0-9a-f]{32}$' -Message ("Unexpected auth-request output: " + $stdout)
    } finally {
        $udp.Close()
        Stop-E2EProcessTree -Process $proc
    }
}

Register-E2ETest -Id 'T1-F06-04' -Tier 1 -Feature 'F06' -Name 'notify_pc_stopped_auth sends signed PHONEMIRROR_PC_STOP' -Action {
    $ep = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)
    $udp = New-Object System.Net.Sockets.UdpClient ($ep)
    try {
        $port = ([System.Net.IPEndPoint]$udp.Client.LocalEndPoint).Port
        $udp.Client.ReceiveTimeout = 3000
        $tok = '00112233445566778899aabbccddeeff'
        $res = Invoke-AdbHarness -Arguments @('notify-pc-stop', '--target', "127.0.0.1:$port", '--pin', '482910', '--token', $tok)
        Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "notify-pc-stop must exit 0"

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udp.Receive([ref]$remote)
        $pkt = [System.Text.Encoding]::UTF8.GetString($bytes)
        $parts = $pkt -split '\|'
        Assert-Equal -Actual $parts.Count -Expected 4 -Message "PC_STOP packet must have 4 fields: $pkt"
        Assert-Equal -Actual $parts[0] -Expected 'PHONEMIRROR_PC_STOP' -Message "PC_STOP header mismatch"
        Assert-Equal -Actual $parts[1] -Expected $tok -Message "PC_STOP session_token mismatch"
        $nonce = $parts[2]
        $sig = $parts[3]
        $expectedSig = Get-HmacSha256Hex -Key '482910' -Message ("PC_STOP|{0}|{1}" -f $tok, $nonce)
        Assert-Equal -Actual $sig -Expected $expectedSig -Message "PC_STOP HMAC signature mismatch"
    } finally {
        $udp.Close()
    }
}

Register-E2ETest -Id 'T1-F06-05' -Tier 1 -Feature 'F06' -Name 'check_phone_stopped_auth and verify_phone_stop_packet accept valid STOP' -Action {
    $harness = Get-RustAdbHarnessExe
    $ep = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)
    $udp = New-Object System.Net.Sockets.UdpClient ($ep)
    $proc = $null
    $tok = '00112233445566778899aabbccddeeff'
    try {
        $port = ([System.Net.IPEndPoint]$udp.Client.LocalEndPoint).Port
        $udp.Client.ReceiveTimeout = 3000

        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $harness
        $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments @('check-phone-stop', '--target', "127.0.0.1:$port", '--pin', '482910', '--token', $tok, '--timeout-ms', '3000')
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        Register-E2ETrackedProcess -Process $proc

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udp.Receive([ref]$remote)
        $pkt = [System.Text.Encoding]::UTF8.GetString($bytes)
        $parts = $pkt -split '\|'
        Assert-Equal -Actual $parts.Count -Expected 4 -Message "PING packet must have 4 fields: $pkt"
        Assert-Equal -Actual $parts[0] -Expected 'PHONEMIRROR_PING' -Message "PING header mismatch"
        Assert-Equal -Actual $parts[1] -Expected $tok -Message "PING token mismatch"
        $nonce = $parts[2]
        $pingSig = $parts[3]
        $expectedPingSig = Get-HmacSha256Hex -Key '482910' -Message ("PING|{0}|{1}" -f $tok, $nonce)
        Assert-Equal -Actual $pingSig -Expected $expectedPingSig -Message "PING HMAC mismatch"

        $stopSig = Get-HmacSha256Hex -Key '482910' -Message ("STOP|{0}|{1}" -f $tok, $nonce)
        $reply = "PHONEMIRROR_STOP|{0}|{1}" -f $nonce, $stopSig
        $replyBytes = [System.Text.Encoding]::UTF8.GetBytes($reply)
        $null = $udp.Send($replyBytes, $replyBytes.Length, $remote)

        Assert-True -Condition $proc.WaitForExit(4000) -Message "check-phone-stop should exit promptly"
        Assert-Equal -Actual $proc.ExitCode -Expected 0 -Message "check-phone-stop should exit 0"
        Assert-Equal -Actual ($proc.StandardOutput.ReadToEnd().Trim()) -Expected 'true' -Message "Signed STOP reply must return true"
    } finally {
        $udp.Close()
        Stop-E2EProcessTree -Process $proc
    }

    $vNonce = 'abcdef0123456789abcdef0123456789'
    $vSig = Get-HmacSha256Hex -Key '482910' -Message ("STOP|{0}|{1}" -f $tok, $vNonce)
    $vPacket = "PHONEMIRROR_STOP|Pixel|127.0.0.1|{0}|{1}" -f $vNonce, $vSig
    $vRes = Invoke-AdbHarness -Arguments @('verify-phone-stop', '--packet', $vPacket, '--src-ip', '127.0.0.1', '--target-ip', '127.0.0.1', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual $vRes.ExitCode -Expected 0 -Message "verify-phone-stop should exit 0"
    Assert-Equal -Actual ($vRes.Stdout.Trim()) -Expected 'true' -Message "Valid signed 45455 STOP packet must return true"
}

# --- F07: Unused Crates & Legacy Asset Cleanup ---

Register-E2ETest -Id 'T1-F07-01' -Tier 1 -Feature 'F07' -Name 'Workspace Cargo.toml contains only adb and player' -Action {
    $root = Get-E2ERepoRoot
    $metaRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('metadata', '--no-deps', '--format-version', '1', '--offline') -TimeoutSeconds 60
    Assert-Equal -Actual $metaRes.ExitCode -Expected 0 -Message ("cargo metadata failed: " + $metaRes.Stderr)
    $meta = $metaRes.Stdout | ConvertFrom-Json
    $pkgNames = @($meta.packages | ForEach-Object { $_.name } | Sort-Object)
    Assert-Equal -Actual ($pkgNames -join ',') -Expected 'phone_mirror_adb,phone_mirror_player' -Message "Workspace packages must be only phone_mirror_adb and phone_mirror_player"
    $cargoToml = [System.IO.File]::ReadAllText((Join-Path $root 'Cargo.toml'))
    Assert-Contains -Text $cargoToml -Substring 'crates/adb' -Message "Cargo.toml must list crates/adb"
    Assert-Contains -Text $cargoToml -Substring 'crates/player' -Message "Cargo.toml must list crates/player"
}

Register-E2ETest -Id 'T1-F07-02' -Tier 1 -Feature 'F07' -Name 'Unused crate directories removed from crates/' -Action {
    $root = Get-E2ERepoRoot
    foreach ($pruned in @('protocol', 'media', 'input', 'transport', 'session')) {
        $p = Join-Path $root ("crates\" + $pruned)
        Assert-True -Condition (-not (Test-Path -LiteralPath $p)) -Message ("Pruned crate directory must not exist: " + $p)
    }
}

Register-E2ETest -Id 'T1-F07-03' -Tier 1 -Feature 'F07' -Name 'crates/player/Cargo.toml drops unused dependencies' -Action {
    $root = Get-E2ERepoRoot
    $playerToml = [System.IO.File]::ReadAllText((Join-Path $root 'crates\player\Cargo.toml'))
    foreach ($dep in @('phone_mirror_session', 'phone_mirror_protocol', 'phone_mirror_input', 'phone_mirror_media', 'phone_mirror_transport')) {
        Assert-NotContains -Text $playerToml -Substring $dep -Message ("crates/player/Cargo.toml must not depend on " + $dep)
    }
}

Register-E2ETest -Id 'T1-F07-04' -Tier 1 -Feature 'F07' -Name 'Legacy assets/scrcpy-server-v3.1 removed' -Action {
    $root = Get-E2ERepoRoot
    $legacyAsset = Join-Path $root 'assets\scrcpy-server-v3.1'
    Assert-True -Condition (-not (Test-Path -LiteralPath $legacyAsset)) -Message "assets/scrcpy-server-v3.1 must be removed"
}

Register-E2ETest -Id 'T1-F07-05' -Tier 1 -Feature 'F07' -Name 'Full Rust workspace passes tests and clippy -D warnings' -Action {
    $wsTarget = Join-Path $env:TEMP 'phone_mirror_e2e_ws_target'
    $testRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('test', '--workspace', '--offline', '--target-dir', $wsTarget) -TimeoutSeconds 240
    Assert-Equal -Actual $testRes.ExitCode -Expected 0 -Message ("cargo test --workspace failed: " + $testRes.Stderr)

    $clippyRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('clippy', '--workspace', '--all-targets', '--offline', '--target-dir', $wsTarget, '--', '-D', 'warnings') -TimeoutSeconds 240
    Assert-Equal -Actual $clippyRes.ExitCode -Expected 0 -Message ("cargo clippy --workspace failed: " + $clippyRes.Stderr)
}

# --- F08: Player Non-Panicking Startup & scrcpy Discovery ---

Register-E2ETest -Id 'T1-F08-01' -Tier 1 -Feature 'F08' -Name 'resolve_scrcpy_path prioritizes SCRCPY_PATH' -Action {
    $tmp = New-E2ETempDir -Prefix 'f08_01'
    $envDir = Join-Path $tmp 'env'
    $exeDir = Join-Path $tmp 'exe'
    $exeScrcpy = Join-Path $exeDir 'scrcpy'
    $wingetDir = Join-Path $tmp 'winget\Genymobile.scrcpy_1\v1'
    $pathDir = Join-Path $tmp 'path'
    $null = New-Item -ItemType Directory -Path $envDir, $exeScrcpy, $wingetDir, $pathDir -Force

    $expected = Join-Path $envDir 'scrcpy.exe'
    [System.IO.File]::WriteAllText($expected, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $exeScrcpy 'scrcpy.exe'), 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $wingetDir 'scrcpy.exe'), 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'scrcpy.exe'), 'dummy')

    $res = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $exeDir, '--env-scrcpy', $expected, '--winget-root', (Join-Path $tmp 'winget'), '--path-dir', $pathDir)
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("resolve-scrcpy failed: " + $res.Stderr)
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("PATH=" + $expected) -Message "SCRCPY_PATH must take priority"
}

Register-E2ETest -Id 'T1-F08-02' -Tier 1 -Feature 'F08' -Name 'resolve_scrcpy_path prioritizes exe_dir\scrcpy\scrcpy.exe' -Action {
    $tmp = New-E2ETempDir -Prefix 'f08_02'
    $exeDir = Join-Path $tmp 'exe'
    $exeScrcpy = Join-Path $exeDir 'scrcpy'
    $wingetDir = Join-Path $tmp 'winget\Genymobile.scrcpy_1\v1'
    $pathDir = Join-Path $tmp 'path'
    $null = New-Item -ItemType Directory -Path $exeScrcpy, $wingetDir, $pathDir -Force

    $expected = Join-Path $exeScrcpy 'scrcpy.exe'
    [System.IO.File]::WriteAllText($expected, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $wingetDir 'scrcpy.exe'), 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'scrcpy.exe'), 'dummy')

    $res = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $exeDir, '--winget-root', (Join-Path $tmp 'winget'), '--path-dir', $pathDir)
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "resolve-scrcpy failed"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("PATH=" + $expected) -Message "exe_dir\scrcpy\scrcpy.exe must beat WinGet and PATH"
}

Register-E2ETest -Id 'T1-F08-03' -Tier 1 -Feature 'F08' -Name 'resolve_scrcpy_path finds exe_dir\scrcpy.exe' -Action {
    $tmp = New-E2ETempDir -Prefix 'f08_03'
    $exeDir = Join-Path $tmp 'exe'
    $pathDir = Join-Path $tmp 'path'
    $null = New-Item -ItemType Directory -Path $exeDir, $pathDir -Force

    $expected = Join-Path $exeDir 'scrcpy.exe'
    [System.IO.File]::WriteAllText($expected, 'dummy')
    [System.IO.File]::WriteAllText((Join-Path $pathDir 'scrcpy.exe'), 'dummy')

    $res = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $exeDir, '--path-dir', $pathDir)
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "resolve-scrcpy failed"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("PATH=" + $expected) -Message "exe_dir\scrcpy.exe must resolve before PATH"
}

Register-E2ETest -Id 'T1-F08-04' -Tier 1 -Feature 'F08' -Name 'resolve_scrcpy_path falls back to WinGet then PATH' -Action {
    $tmp = New-E2ETempDir -Prefix 'f08_04'
    $emptyExe = Join-Path $tmp 'exe'
    $wingetRoot = Join-Path $tmp 'winget'
    $wingetPkg = Join-Path $wingetRoot 'Genymobile.scrcpy_abc\scrcpy-win64-v9.9'
    $pathDir = Join-Path $tmp 'path'
    $null = New-Item -ItemType Directory -Path $emptyExe, $wingetPkg, $pathDir -Force

    $wingetExe = Join-Path $wingetPkg 'scrcpy.exe'
    $pathExe = Join-Path $pathDir 'scrcpy.exe'
    [System.IO.File]::WriteAllText($wingetExe, 'dummy')
    [System.IO.File]::WriteAllText($pathExe, 'dummy')

    $resWg = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $emptyExe, '--winget-root', $wingetRoot, '--path-dir', $pathDir)
    Assert-Equal -Actual $resWg.ExitCode -Expected 0 -Message "WinGet fallback should succeed"
    Assert-Equal -Actual ($resWg.Stdout.Trim()) -Expected ("PATH=" + $wingetExe) -Message "WinGet scrcpy.exe must beat PATH"

    $emptyWg = Join-Path $tmp 'empty_wg'
    $null = New-Item -ItemType Directory -Path $emptyWg -Force
    $resPath = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $emptyExe, '--winget-root', $emptyWg, '--path-dir', $pathDir)
    Assert-Equal -Actual $resPath.ExitCode -Expected 0 -Message "PATH fallback should succeed"
    Assert-Equal -Actual ($resPath.Stdout.Trim()) -Expected ("PATH=" + $pathExe) -Message "PATH fallback should resolve scrcpy.exe"
}

Register-E2ETest -Id 'T1-F08-05' -Tier 1 -Feature 'F08' -Name 'Player tests pass, zero AdbClient::new().unwrap(), bundled adb.exe priority' -Action {
    $root = Get-E2ERepoRoot
    $playerSrcDir = Join-Path $root 'crates\player\src'
    $rsFiles = @(Get-ChildItem -LiteralPath $playerSrcDir -Filter '*.rs' -Recurse -File)
    foreach ($f in $rsFiles) {
        $txt = [System.IO.File]::ReadAllText($f.FullName)
        Assert-NotMatch -Text $txt -Pattern 'AdbClient::new\(\)\s*\.(unwrap|expect)\s*\(' -Message ("Fatal AdbClient::new().unwrap()/expect() found in " + $f.Name)
    }

    $playerTarget = Join-Path $env:TEMP 'phone_mirror_e2e_player_target'
    $testRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('test', '-p', 'phone_mirror_player', '--offline', '--target-dir', $playerTarget) -TimeoutSeconds 240
    Assert-Equal -Actual $testRes.ExitCode -Expected 0 -Message ("cargo test -p phone_mirror_player failed: " + $testRes.Stderr)

    $freshGui = Get-FreshGuiExe
    $sandbox = New-E2ETempDir -Prefix 'f08_05_gui'
    $scrcpySub = Join-Path $sandbox 'scrcpy'
    $decoyDir = Join-Path $sandbox 'decoy'
    $emptyLocal = Join-Path $sandbox 'localapp'
    $null = New-Item -ItemType Directory -Path $scrcpySub, $decoyDir, $emptyLocal -Force

    $sandboxGui = Join-Path $sandbox 'phone_mirror_gui.exe'
    Copy-Item -LiteralPath $freshGui -Destination $sandboxGui -Force

    $bundledLog = Join-Path $sandbox 'bundled_adb.log'
    $decoyLog = Join-Path $sandbox 'decoy_adb.log'

    $bundledCs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string log = Environment.GetEnvironmentVariable("PM_BUNDLED_LOG");
        if (!string.IsNullOrEmpty(log)) {
            File.AppendAllText(log, string.Join("|", args) + Environment.NewLine);
        }
        Console.WriteLine("List of devices attached");
        return 0;
    }
}
'@
    $decoyCs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string log = Environment.GetEnvironmentVariable("PM_DECOY_LOG");
        if (!string.IsNullOrEmpty(log)) {
            File.AppendAllText(log, string.Join("|", args) + Environment.NewLine);
        }
        Console.WriteLine("List of devices attached");
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath (Join-Path $scrcpySub 'adb.exe') -CSharpSource $bundledCs
    $null = New-MockExecutable -OutPath (Join-Path $decoyDir 'adb.exe') -CSharpSource $decoyCs

    $isoEnv = Get-IsolatedEnv -Overrides @{
        PATH           = $decoyDir
        LOCALAPPDATA   = $emptyLocal
        ADB_PATH       = ''
        SCRCPY_PATH    = ''
        ANDROID_HOME   = ''
        PM_BUNDLED_LOG = $bundledLog
        PM_DECOY_LOG   = $decoyLog
    }

    $proc = Start-NativeProcess -FilePath $sandboxGui -WorkingDirectory $sandbox -Environment $isoEnv
    $deadline = [DateTime]::UtcNow.AddMilliseconds(4000)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (Test-Path -LiteralPath $bundledLog) {
            break
        }
        Start-Sleep -Milliseconds 150
    }
    Assert-True -Condition (-not $proc.HasExited) -Message ("phone_mirror_gui.exe exited unexpectedly with code " + $proc.ExitCode)
    Assert-FileExists -Path $bundledLog -Message "Bundled <exe_dir>\scrcpy\adb.exe must be invoked at startup"
    Assert-True -Condition (-not (Test-Path -LiteralPath $decoyLog)) -Message "Decoy PATH adb.exe must NOT be invoked ahead of bundled adb.exe"
}

# --- F09: Player Mutex Resilience & Dead Code Cleanup ---

Register-E2ETest -Id 'T1-F09-01' -Tier 1 -Feature 'F09' -Name 'Zero .lock().unwrap() in crates/player/src production code' -Action {
    $root = Get-E2ERepoRoot
    $playerSrcDir = Join-Path $root 'crates\player\src'
    $rsFiles = @(Get-ChildItem -LiteralPath $playerSrcDir -Filter '*.rs' -Recurse -File)
    $foundResilient = $false
    foreach ($f in $rsFiles) {
        $txt = [System.IO.File]::ReadAllText($f.FullName)
        $prodTxt = ($txt -split '#\[cfg\(test\)\]')[0]
        Assert-NotMatch -Text $prodTxt -Pattern '\.lock\(\)\s*\.(unwrap|expect)\s*\(' -Message ("Unsafe .lock().unwrap()/expect() found in production code of " + $f.Name)
        if ($prodTxt -match 'into_inner\(\)' -or $prodTxt -match 'lock_resilient') {
            $foundResilient = $true
        }
    }
    Assert-True -Condition $foundResilient -Message "crates/player/src must use poison-resilient mutex recovery (into_inner / lock_resilient)"
}

Register-E2ETest -Id 'T1-F09-02' -Tier 1 -Feature 'F09' -Name 'Poisoned child_log mutex recovers cleanly' -Action {
    $res = Invoke-PlayerHarness -Arguments @('mutex-poison', '--panics', '1', '--lines', '5', '--error-tail', 'ERROR: test failure')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("mutex-poison failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'COUNT=6' -Message "Recovered vector should contain all 6 lines"
    Assert-Contains -Text $res.Stdout -Substring 'MSG=Erro: test failure' -Message "friendly_error must parse ERROR line from recovered log"
}

Register-E2ETest -Id 'T1-F09-03' -Tier 1 -Feature 'F09' -Name 'Dead App::connect() removed and zero dead_code warnings' -Action {
    $root = Get-E2ERepoRoot
    $mainRs = [System.IO.File]::ReadAllText((Join-Path $root 'crates\player\src\main.rs'))
    Assert-NotMatch -Text $mainRs -Pattern 'fn\s+connect\s*\(\s*&mut\s+self\s*\)' -Message "Dead fn connect(&mut self) must be removed from main.rs"
    Assert-NotContains -Text $mainRs -Substring '#[allow(dead_code)]' -Message "Do not mask dead code with #[allow(dead_code)]"

    $playerTarget = Join-Path $env:TEMP 'phone_mirror_e2e_player_target'
    $chkRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('check', '-p', 'phone_mirror_player', '--offline', '--target-dir', $playerTarget) -TimeoutSeconds 180
    Assert-Equal -Actual $chkRes.ExitCode -Expected 0 -Message ("cargo check failed: " + $chkRes.Stderr)
    Assert-NotContains -Text $chkRes.Stderr -Substring 'never used' -Message "Zero dead_code warnings allowed in phone_mirror_player"
}

Register-E2ETest -Id 'T1-F09-04' -Tier 1 -Feature 'F09' -Name 'cargo clippy -p phone_mirror_player --all-targets clean' -Action {
    $playerTarget = Join-Path $env:TEMP 'phone_mirror_e2e_player_target'
    $res = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('clippy', '-p', 'phone_mirror_player', '--all-targets', '--offline', '--target-dir', $playerTarget, '--', '-D', 'warnings') -TimeoutSeconds 240
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("cargo clippy -p phone_mirror_player failed: " + $res.Stderr)
}

Register-E2ETest -Id 'T1-F09-05' -Tier 1 -Feature 'F09' -Name 'phone_mirror_gui.exe builds cleanly in release' -Action {
    $exe = Get-FreshGuiExe
    Assert-FileExists -Path $exe -Message "Release phone_mirror_gui.exe must exist"
    $info = Get-Item -LiteralPath $exe
    Assert-True -Condition ($info.Length -gt 0) -Message "Release phone_mirror_gui.exe must be non-empty"
}

# --- F10: Player Wi-Fi Pairing UI, LAN PIN & Auto-Reconnect ---

Register-E2ETest -Id 'T1-F10-01' -Tier 1 -Feature 'F10' -Name 'Pair validator accepts valid ip:port + code and main.rs wires adb.pair' -Action {
    $res = Invoke-PlayerHarness -Arguments @('validate-pair', '--ip-port', '192.168.1.50:37123', '--code', '482910')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("validate-pair failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'OK|192.168.1.50:37123|482910' -Message "Valid pair input should return OK"

    $root = Get-E2ERepoRoot
    $allPlayerRs = (@(Get-ChildItem -LiteralPath (Join-Path $root 'crates\player\src') -Filter '*.rs' -Recurse -File) | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName) }) -join "`n"
    Assert-Match -Text $allPlayerRs -Pattern '\.pair\s*\(' -Message "crates/player/src must wire adb.pair(...) handler"
}

Register-E2ETest -Id 'T1-F10-02' -Tier 1 -Feature 'F10' -Name 'Direct ip:port connect path wired with connect_tcp' -Action {
    $res = Invoke-PlayerHarness -Arguments @('validate-pair', '--ip-port', '192.168.1.50:5555', '--code', '000000')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "ip:port syntax validation must succeed"

    $root = Get-E2ERepoRoot
    $allPlayerRs = (@(Get-ChildItem -LiteralPath (Join-Path $root 'crates\player\src') -Filter '*.rs' -Recurse -File) | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName) }) -join "`n"
    Assert-Match -Text $allPlayerRs -Pattern '\.connect_tcp\s*\(' -Message "crates/player/src must wire adb.connect_tcp(...) for direct Wi-Fi connect"
}

Register-E2ETest -Id 'T1-F10-03' -Tier 1 -Feature 'F10' -Name '6-digit Companion PIN validated and wired to request_stream_authorization_with_pin' -Action {
    $res = Invoke-PlayerHarness -Arguments @('validate-pin', '--pin', '482910')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("validate-pin failed: " + $res.Stderr)
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected 'PIN=482910' -Message "Valid 6-digit PIN should normalize and pass"

    $root = Get-E2ERepoRoot
    $allPlayerRs = (@(Get-ChildItem -LiteralPath (Join-Path $root 'crates\player\src') -Filter '*.rs' -Recurse -File) | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName) }) -join "`n"
    Assert-Contains -Text $allPlayerRs -Substring 'request_stream_authorization_with_pin' -Message "crates/player/src must call authenticated request_stream_authorization_with_pin"
    Assert-NotContains -Text $allPlayerRs -Substring 'request_stream_authorization_blocking' -Message "Legacy unauthenticated request_stream_authorization_blocking must be removed"
}

Register-E2ETest -Id 'T1-F10-04' -Tier 1 -Feature 'F10' -Name 'Authenticated 45455 PHONEMIRROR_STOP accepted by should_accept_phone_stop' -Action {
    $tok = '00112233445566778899aabbccddeeff'
    $nonce = 'fedcba9876543210fedcba9876543210'
    $sig = Get-HmacSha256Hex -Key '482910' -Message ("STOP|{0}|{1}" -f $tok, $nonce)
    $pkt = "PHONEMIRROR_STOP|Pixel|192.168.1.50|{0}|{1}" -f $nonce, $sig

    $res = Invoke-PlayerHarness -Arguments @('verify-stop', '--packet', $pkt, '--src-ip', '192.168.1.50', '--target-ip', '192.168.1.50', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "Valid signed PHONEMIRROR_STOP must be accepted"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected 'ACCEPTED=true' -Message "ACCEPTED=true expected"
}

Register-E2ETest -Id 'T1-F10-05' -Tier 1 -Feature 'F10' -Name 'Bounded auto-reconnect recovers on transient drop within budget' -Action {
    $res = Invoke-PlayerHarness -Arguments @('reconnect', '--exits', '1,1,0', '--max-retries', '3')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("reconnect failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'ATTEMPTS=2' -Message "Two unexpected exits should consume 2 attempts"
    Assert-Contains -Text $res.Stdout -Substring 'STOPPED_REASON=recovered' -Message "Exit 0 after transient drops should report recovered"
}

# --- F11: Player Media & Profile Controls ---

Register-E2ETest -Id 'T1-F11-01' -Tier 1 -Feature 'F11' -Name 'Competitivo profile emits 120 FPS args' -Action {
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', '192.168.1.50:5555', '--profile', 'competitivo', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("build-scrcpy-args failed: " + $res.Stderr)
    foreach ($expected in @('ARG:--serial=192.168.1.50:5555', 'ARG:--max-fps=120', 'ARG:--video-bit-rate=16M', 'ARG:--keyboard=uhid', 'ARG:--gamepad=uhid', 'ARG:--stay-awake', 'ARG:--window-title=PhoneMirror')) {
        Assert-Contains -Text $res.Stdout -Substring $expected -Message ("Missing expected Competitivo arg: " + $expected)
    }
}

Register-E2ETest -Id 'T1-F11-02' -Tier 1 -Feature 'F11' -Name 'Produtividade profile emits 60 FPS args' -Action {
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', '192.168.1.50:5555', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("build-scrcpy-args failed: " + $res.Stderr)
    foreach ($expected in @('ARG:--max-fps=60', 'ARG:--video-bit-rate=8M', 'ARG:--max-size=1920')) {
        Assert-Contains -Text $res.Stdout -Substring $expected -Message ("Missing expected Produtividade arg: " + $expected)
    }
}

Register-E2ETest -Id 'T1-F11-03' -Tier 1 -Feature 'F11' -Name 'Economia profile emits 30 FPS args' -Action {
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', '192.168.1.50:5555', '--profile', 'economia', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("build-scrcpy-args failed: " + $res.Stderr)
    foreach ($expected in @('ARG:--max-fps=30', 'ARG:--video-bit-rate=4M', 'ARG:--max-size=1280')) {
        Assert-Contains -Text $res.Stdout -Substring $expected -Message ("Missing expected Economia arg: " + $expected)
    }
}

Register-E2ETest -Id 'T1-F11-04' -Tier 1 -Feature 'F11' -Name 'Codec selector emits h264, h265, and av1' -Action {
    foreach ($c in @('h264', 'h265', 'av1')) {
        $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', $c, '--audio', 'true', '--screen-off', 'false')
        Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("build-scrcpy-args failed for codec " + $c)
        Assert-Contains -Text $res.Stdout -Substring ("ARG:--video-codec=" + $c) -Message ("Expected video-codec=" + $c)
    }
}

Register-E2ETest -Id 'T1-F11-05' -Tier 1 -Feature 'F11' -Name 'Audio toggle, MP4 recording, and screen-off emit exact flags' -Action {
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'false', '--record', 'C:\rec\out.mp4', '--screen-off', 'true')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("build-scrcpy-args failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'ARG:--no-audio' -Message "audio=false must emit --no-audio"
    Assert-Contains -Text $res.Stdout -Substring 'ARG:--record=C:\rec\out.mp4' -Message "record path must emit --record=..."
    Assert-Contains -Text $res.Stdout -Substring 'ARG:--turn-screen-off' -Message "screen-off=true must emit --turn-screen-off"
}
