# Tier 2 (Boundary, Invalid Input, Error & Security Rejection) E2E Tests for F04-F11.
# Pure 7-bit ASCII only.

Set-StrictMode -Version Latest

# --- F04: ADB Binary Resolution & Non-Fatal Init (Boundary / Error) ---

Register-E2ETest -Id 'T2-F04-01' -Tier 2 -Feature 'F04' -Name 'Missing adb.exe everywhere returns AdbError::NotFound' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 't2_f04_01'
    $exeDir = Join-Path $tmp 'app'
    $emptyDir = Join-Path $tmp 'empty'
    $null = New-Item -ItemType Directory -Path $exeDir, $emptyDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force

    $isoEnv = Get-IsolatedEnv -Overrides @{
        PATH         = $emptyDir
        LOCALAPPDATA = $emptyDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 2 -Message "Missing adb.exe must exit 2 (NotFound)"
    Assert-Contains -Text $res.Stdout -Substring 'ERR|NotFound|' -Message "Must return AdbError::NotFound instead of fallback 'adb'"
}

Register-E2ETest -Id 'T2-F04-02' -Tier 2 -Feature 'F04' -Name 'Non-existent ADB_PATH falls through safely without panic' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 't2_f04_02'
    $exeDir = Join-Path $tmp 'app'
    $emptyDir = Join-Path $tmp 'empty'
    $null = New-Item -ItemType Directory -Path $exeDir, $emptyDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force

    $missingEnv = Get-IsolatedEnv -Overrides @{
        ADB_PATH     = 'Z:\nonexistent_pm_dir\adb.exe'
        PATH         = $emptyDir
        LOCALAPPDATA = $emptyDir
    }
    $resMiss = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $missingEnv -TimeoutSeconds 15
    Assert-Equal -Actual $resMiss.ExitCode -Expected 2 -Message "Non-existent ADB_PATH alone must exit 2 (NotFound)"

    $scrcpySub = Join-Path $exeDir 'scrcpy'
    $null = New-Item -ItemType Directory -Path $scrcpySub -Force
    $bundledAdb = Join-Path $scrcpySub 'adb.exe'
    [System.IO.File]::WriteAllText($bundledAdb, 'dummy')
    $resFall = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $missingEnv -TimeoutSeconds 15
    Assert-Equal -Actual $resFall.ExitCode -Expected 0 -Message "Non-existent ADB_PATH should fall through to bundled scrcpy\adb.exe"
    Assert-Equal -Actual ($resFall.Stdout.Trim()) -Expected ("OK|" + $bundledAdb) -Message "Should resolve bundled scrcpy\adb.exe"
}

Register-E2ETest -Id 'T2-F04-03' -Tier 2 -Feature 'F04' -Name 'Directory named adb.exe is rejected by is_file() check' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 't2_f04_03'
    $exeDir = Join-Path $tmp 'app'
    $emptyDir = Join-Path $tmp 'empty'
    $dirNamedAdb = Join-Path $exeDir 'adb.exe'
    $null = New-Item -ItemType Directory -Path $exeDir, $emptyDir, $dirNamedAdb -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force

    $isoEnv = Get-IsolatedEnv -Overrides @{
        PATH         = $emptyDir
        LOCALAPPDATA = $emptyDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 2 -Message "Directory named adb.exe must not be treated as valid executable"
    Assert-Contains -Text $res.Stdout -Substring 'ERR|NotFound|' -Message "Must return NotFound when adb.exe is a directory"
}

Register-E2ETest -Id 'T2-F04-04' -Tier 2 -Feature 'F04' -Name 'Empty ADB_PATH="" is ignored safely' -Action {
    $harness = Get-RustAdbHarnessExe
    $tmp = New-E2ETempDir -Prefix 't2_f04_04'
    $exeDir = Join-Path $tmp 'app'
    $scrcpySub = Join-Path $exeDir 'scrcpy'
    $emptyDir = Join-Path $tmp 'empty'
    $null = New-Item -ItemType Directory -Path $exeDir, $scrcpySub, $emptyDir -Force

    $copiedHarness = Join-Path $exeDir 'rust_adb_harness.exe'
    Copy-Item -LiteralPath $harness -Destination $copiedHarness -Force
    $bundledAdb = Join-Path $scrcpySub 'adb.exe'
    [System.IO.File]::WriteAllText($bundledAdb, 'dummy')

    $isoEnv = Get-IsolatedEnv -Overrides @{
        ADB_PATH     = ''
        PATH         = $emptyDir
        LOCALAPPDATA = $emptyDir
    }
    $res = Invoke-NativeCommand -FilePath $copiedHarness -Arguments @('resolve-adb-new') -Environment $isoEnv -TimeoutSeconds 15
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "Empty ADB_PATH should fall through to bundled adb.exe"
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected ("OK|" + $bundledAdb) -Message "Expected bundled scrcpy\adb.exe"
}

Register-E2ETest -Id 'T2-F04-05' -Tier 2 -Feature 'F04' -Name 'adb.exe non-zero execution failure maps to ProcessFailed' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f04_05'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $cs = @'
using System;
public class Program {
    public static int Main(string[] args) {
        Console.Error.WriteLine("error: device not found");
        return 1;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '192.168.1.50:37123', '--code', '482910')
    Assert-Equal -Actual $res.ExitCode -Expected 3 -Message "Non-zero adb exit must map to ProcessFailed (exit 3)"
    Assert-Contains -Text $res.Stdout -Substring 'ERR|ProcessFailed|error: device not found' -Message "Stderr message must propagate in ProcessFailed"
}

# --- F05: ADB Wi-Fi Pairing (Boundary / Error) ---

Register-E2ETest -Id 'T2-F05-01' -Tier 2 -Feature 'F05' -Name 'Empty ip_port rejected without spawning adb.exe' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f05_01'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $sentinel = Join-Path $tmp 'spawned.txt'
    $cs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string s = Environment.GetEnvironmentVariable("PM_SPAWN_SENTINEL");
        if (!string.IsNullOrEmpty(s)) { File.WriteAllText(s, "spawned"); }
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '', '--code', '123456') -Environment @{ PM_SPAWN_SENTINEL = $sentinel }
    Assert-Equal -Actual $res.ExitCode -Expected 2 -Message "Empty ip_port must return InvalidInput (exit 2)"
    Assert-Contains -Text $res.Stdout -Substring 'ERR|InvalidInput|' -Message "Expected ERR|InvalidInput"
    Assert-True -Condition (-not (Test-Path -LiteralPath $sentinel)) -Message "adb.exe must NOT be spawned on invalid ip_port"
}

Register-E2ETest -Id 'T2-F05-02' -Tier 2 -Feature 'F05' -Name 'ip_port missing port rejected' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f05_02'
    $mockAdb = Join-Path $tmp 'adb.exe'
    [System.IO.File]::WriteAllText($mockAdb, 'dummy')
    $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '192.168.1.50', '--code', '123456')
    Assert-Equal -Actual $res.ExitCode -Expected 2 -Message "ip_port without :port must return InvalidInput"
    Assert-Contains -Text $res.Stdout -Substring 'ERR|InvalidInput|' -Message "Expected ERR|InvalidInput"
}

Register-E2ETest -Id 'T2-F05-03' -Tier 2 -Feature 'F05' -Name 'ip_port with invalid port (0, 70000, abc) rejected' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f05_03'
    $mockAdb = Join-Path $tmp 'adb.exe'
    [System.IO.File]::WriteAllText($mockAdb, 'dummy')
    foreach ($badAddr in @('192.168.1.50:0', '192.168.1.50:70000', '192.168.1.50:abc')) {
        $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', $badAddr, '--code', '123456')
        Assert-Equal -Actual $res.ExitCode -Expected 2 -Message ("Invalid port must fail: " + $badAddr)
        Assert-Contains -Text $res.Stdout -Substring 'ERR|InvalidInput|' -Message ("Expected ERR|InvalidInput for " + $badAddr)
    }
}

Register-E2ETest -Id 'T2-F05-04' -Tier 2 -Feature 'F05' -Name 'Empty or malformed pairing codes rejected without spawning' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f05_04'
    $mockAdb = Join-Path $tmp 'adb.exe'
    $sentinel = Join-Path $tmp 'spawned.txt'
    $cs = @'
using System;
using System.IO;
public class Program {
    public static int Main(string[] args) {
        string s = Environment.GetEnvironmentVariable("PM_SPAWN_SENTINEL");
        if (!string.IsNullOrEmpty(s)) { File.WriteAllText(s, "spawned"); }
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockAdb -CSharpSource $cs
    foreach ($badCode in @('', '12 34', '-v', '123|456')) {
        $res = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockAdb, '--ip-port', '192.168.1.50:37123', '--code', $badCode) -Environment @{ PM_SPAWN_SENTINEL = $sentinel }
        Assert-Equal -Actual $res.ExitCode -Expected 2 -Message ("Malformed code must return InvalidInput: '" + $badCode + "'")
        Assert-Contains -Text $res.Stdout -Substring 'ERR|InvalidInput|' -Message ("Expected ERR|InvalidInput for '" + $badCode + "'")
    }
    Assert-True -Condition (-not (Test-Path -LiteralPath $sentinel)) -Message "adb.exe must NOT be spawned on malformed pairing codes"
}

Register-E2ETest -Id 'T2-F05-05' -Tier 2 -Feature 'F05' -Name 'Failed adb pair stdout or non-zero exit returns ProcessFailed' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f05_05'
    $mockExit0Fail = Join-Path $tmp 'adb_fail0.exe'
    $cs0 = @'
using System;
public class Program {
    public static int Main(string[] args) {
        Console.WriteLine("Failed: Wrong pairing code");
        return 0;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockExit0Fail -CSharpSource $cs0
    $res0 = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockExit0Fail, '--ip-port', '192.168.1.50:37123', '--code', '482910')
    Assert-Equal -Actual $res0.ExitCode -Expected 3 -Message "stdout 'Failed: ...' even on exit 0 must return ProcessFailed"
    Assert-Contains -Text $res0.Stdout -Substring 'ERR|ProcessFailed|Failed: Wrong pairing code' -Message "Failure message must propagate"

    $mockExit1 = Join-Path $tmp 'adb_fail1.exe'
    $cs1 = @'
using System;
public class Program {
    public static int Main(string[] args) {
        Console.Error.WriteLine("protocol fault (couldn't read status)");
        return 1;
    }
}
'@
    $null = New-MockExecutable -OutPath $mockExit1 -CSharpSource $cs1
    $res1 = Invoke-AdbHarness -Arguments @('pair', '--adb-path', $mockExit1, '--ip-port', '192.168.1.50:37123', '--code', '482910')
    Assert-Equal -Actual $res1.ExitCode -Expected 3 -Message "Non-zero exit must return ProcessFailed"
    Assert-Contains -Text $res1.Stdout -Substring 'ERR|ProcessFailed|' -Message "Expected ERR|ProcessFailed"
}

# --- F06: Rust Authenticated LAN UDP Protocol (Security Rejection) ---

Register-E2ETest -Id 'T2-F06-01' -Tier 2 -Feature 'F06' -Name 'Invalid target IP or PIN rejected before socket bind' -Action {
    $rBadIp = Invoke-AdbHarness -Arguments @('auth-request', '--target', 'not_an_ip', '--pin', '123456')
    Assert-Equal -Actual $rBadIp.ExitCode -Expected 2 -Message "Invalid IP must return InvalidInput (exit 2)"
    Assert-Contains -Text $rBadIp.Stdout -Substring 'ERR|InvalidInput|' -Message "Expected ERR|InvalidInput for invalid IP"

    foreach ($badPin in @('12345', '12ab56')) {
        $rBadPin = Invoke-AdbHarness -Arguments @('auth-request', '--target', '127.0.0.1:45454', '--pin', $badPin, '--timeout-ms', '200')
        Assert-Equal -Actual $rBadPin.ExitCode -Expected 2 -Message ("Invalid PIN must return InvalidInput: " + $badPin)
        Assert-Contains -Text $rBadPin.Stdout -Substring 'ERR|InvalidInput|' -Message ("Expected ERR|InvalidInput for PIN " + $badPin)
    }
}

Register-E2ETest -Id 'T2-F06-02' -Tier 2 -Feature 'F06' -Name 'Spoofed ACCEPT from wrong source IP ignored and AUTH_FAILED rejected' -Action {
    $harness = Get-RustAdbHarnessExe
    $ep1 = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)
    $ep2 = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.2'), 0)
    $udpTarget = New-Object System.Net.Sockets.UdpClient ($ep1)
    $udpSpoof = New-Object System.Net.Sockets.UdpClient ($ep2)
    $proc = $null
    try {
        $port = ([System.Net.IPEndPoint]$udpTarget.Client.LocalEndPoint).Port
        $udpTarget.Client.ReceiveTimeout = 3000

        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $harness
        $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments @('auth-request', '--target', "127.0.0.1:$port", '--pin', '482910', '--timeout-ms', '900')
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        Register-E2ETrackedProcess -Process $proc

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udpTarget.Receive([ref]$remote)
        $parts = ([System.Text.Encoding]::UTF8.GetString($bytes)) -split '\|'
        $nonce = $parts[2]
        $tok = $parts[3]

        $respSig = Get-HmacSha256Hex -Key '482910' -Message ("ACCEPT|{0}|{1}" -f $nonce, $tok)
        $spoofReply = [System.Text.Encoding]::UTF8.GetBytes(("PHONEMIRROR_ACCEPT|{0}|{1}" -f $nonce, $respSig))
        $null = $udpSpoof.Send($spoofReply, $spoofReply.Length, $remote)

        Assert-True -Condition $proc.WaitForExit(3000) -Message "auth-request should time out when only spoofed IP replies"
        Assert-Equal -Actual $proc.ExitCode -Expected 5 -Message "Spoofed source IP 127.0.0.2 ACCEPT must be ignored (Timeout exit 5)"
    } finally {
        $udpTarget.Close()
        $udpSpoof.Close()
        Stop-E2EProcessTree -Process $proc
    }

    # Verify AUTH_FAILED handling from legitimate target IP
    $udpAuth = New-Object System.Net.Sockets.UdpClient ((New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)))
    $proc2 = $null
    try {
        $port2 = ([System.Net.IPEndPoint]$udpAuth.Client.LocalEndPoint).Port
        $udpAuth.Client.ReceiveTimeout = 3000
        $psi2 = New-Object System.Diagnostics.ProcessStartInfo
        $psi2.FileName = $harness
        $psi2.Arguments = ConvertTo-ProcessArgumentString -Arguments @('auth-request', '--target', "127.0.0.1:$port2", '--pin', '482910', '--timeout-ms', '3000')
        $psi2.UseShellExecute = $false
        $psi2.CreateNoWindow = $true
        $psi2.RedirectStandardOutput = $true
        $psi2.RedirectStandardError = $true
        $proc2 = [System.Diagnostics.Process]::Start($psi2)
        Register-E2ETrackedProcess -Process $proc2

        $remote2 = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes2 = $udpAuth.Receive([ref]$remote2)
        $nonce2 = (([System.Text.Encoding]::UTF8.GetString($bytes2)) -split '\|')[2]
        $failBytes = [System.Text.Encoding]::UTF8.GetBytes("PHONEMIRROR_AUTH_FAILED|" + $nonce2)
        $null = $udpAuth.Send($failBytes, $failBytes.Length, $remote2)

        Assert-True -Condition $proc2.WaitForExit(3000) -Message "auth-request should exit immediately on AUTH_FAILED"
        Assert-Equal -Actual $proc2.ExitCode -Expected 3 -Message "AUTH_FAILED must exit 3"
        Assert-Contains -Text $proc2.StandardOutput.ReadToEnd() -Substring 'ERR|AuthFailed|' -Message "Expected ERR|AuthFailed"
    } finally {
        $udpAuth.Close()
        Stop-E2EProcessTree -Process $proc2
    }
}

Register-E2ETest -Id 'T2-F06-03' -Tier 2 -Feature 'F06' -Name 'ACCEPT with mismatched nonce is rejected' -Action {
    $harness = Get-RustAdbHarnessExe
    $udp = New-Object System.Net.Sockets.UdpClient ((New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)))
    $proc = $null
    try {
        $port = ([System.Net.IPEndPoint]$udp.Client.LocalEndPoint).Port
        $udp.Client.ReceiveTimeout = 3000
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $harness
        $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments @('auth-request', '--target', "127.0.0.1:$port", '--pin', '482910', '--timeout-ms', '900')
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        Register-E2ETrackedProcess -Process $proc

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udp.Receive([ref]$remote)
        $parts = ([System.Text.Encoding]::UTF8.GetString($bytes)) -split '\|'
        $tok = $parts[3]
        $badNonce = 'ffffffffffffffffffffffffffffffff'
        $respSig = Get-HmacSha256Hex -Key '482910' -Message ("ACCEPT|{0}|{1}" -f $badNonce, $tok)
        $replyBytes = [System.Text.Encoding]::UTF8.GetBytes(("PHONEMIRROR_ACCEPT|{0}|{1}" -f $badNonce, $respSig))
        $null = $udp.Send($replyBytes, $replyBytes.Length, $remote)

        Assert-True -Condition $proc.WaitForExit(3000) -Message "auth-request should time out on wrong nonce"
        Assert-Equal -Actual $proc.ExitCode -Expected 5 -Message "Mismatched nonce ACCEPT must be ignored (Timeout exit 5)"
    } finally {
        $udp.Close()
        Stop-E2EProcessTree -Process $proc
    }
}

Register-E2ETest -Id 'T2-F06-04' -Tier 2 -Feature 'F06' -Name 'ACCEPT with tampered resp_sig is rejected' -Action {
    $harness = Get-RustAdbHarnessExe
    $udp = New-Object System.Net.Sockets.UdpClient ((New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)))
    $proc = $null
    try {
        $port = ([System.Net.IPEndPoint]$udp.Client.LocalEndPoint).Port
        $udp.Client.ReceiveTimeout = 3000
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $harness
        $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments @('auth-request', '--target', "127.0.0.1:$port", '--pin', '482910', '--timeout-ms', '900')
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        Register-E2ETrackedProcess -Process $proc

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udp.Receive([ref]$remote)
        $parts = ([System.Text.Encoding]::UTF8.GetString($bytes)) -split '\|'
        $nonce = $parts[2]
        $tok = $parts[3]
        $respSig = Get-HmacSha256Hex -Key '482910' -Message ("ACCEPT|{0}|{1}" -f $nonce, $tok)
        $lastChar = $respSig.Substring($respSig.Length - 1, 1)
        $flipped = if ($lastChar -eq '0') { '1' } else { '0' }
        $badSig = $respSig.Substring(0, $respSig.Length - 1) + $flipped
        $replyBytes = [System.Text.Encoding]::UTF8.GetBytes(("PHONEMIRROR_ACCEPT|{0}|{1}" -f $nonce, $badSig))
        $null = $udp.Send($replyBytes, $replyBytes.Length, $remote)

        Assert-True -Condition $proc.WaitForExit(3000) -Message "auth-request should time out on tampered resp_sig"
        Assert-Equal -Actual $proc.ExitCode -Expected 5 -Message "Tampered resp_sig must be rejected (Timeout exit 5)"
    } finally {
        $udp.Close()
        Stop-E2EProcessTree -Process $proc
    }
}

Register-E2ETest -Id 'T2-F06-05' -Tier 2 -Feature 'F06' -Name 'verify_phone_stop_packet and constant_time_eq reject spoofing, tampering, and unequal lengths' -Action {
    $tok = '00112233445566778899aabbccddeeff'
    $nonce = 'abcdef0123456789abcdef0123456789'
    $validSig = Get-HmacSha256Hex -Key '482910' -Message ("STOP|{0}|{1}" -f $tok, $nonce)
    $validPkt = "PHONEMIRROR_STOP|Pixel|127.0.0.1|{0}|{1}" -f $nonce, $validSig

    $rSpoofIp = Invoke-AdbHarness -Arguments @('verify-phone-stop', '--packet', $validPkt, '--src-ip', '10.0.0.99', '--target-ip', '127.0.0.1', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual ($rSpoofIp.Stdout.Trim()) -Expected 'false' -Message "Spoofed src_ip must return false"

    $badSig = $validSig.Substring(0, $validSig.Length - 1) + $(if ($validSig.EndsWith('0')) { '1' } else { '0' })
    $badSigPkt = "PHONEMIRROR_STOP|Pixel|127.0.0.1|{0}|{1}" -f $nonce, $badSig
    $rBadSig = Invoke-AdbHarness -Arguments @('verify-phone-stop', '--packet', $badSigPkt, '--src-ip', '127.0.0.1', '--target-ip', '127.0.0.1', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual ($rBadSig.Stdout.Trim()) -Expected 'false' -Message "Tampered HMAC must return false"

    $rTrunc = Invoke-AdbHarness -Arguments @('verify-phone-stop', '--packet', 'PHONEMIRROR_STOP|Pixel|127.0.0.1', '--src-ip', '127.0.0.1', '--target-ip', '127.0.0.1', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual ($rTrunc.Stdout.Trim()) -Expected 'false' -Message "Truncated legacy packet must return false"

    $rWrongTok = Invoke-AdbHarness -Arguments @('verify-phone-stop', '--packet', $validPkt, '--src-ip', '127.0.0.1', '--target-ip', '127.0.0.1', '--pin', '482910', '--token', 'ffffffffffffffffffffffffffffffff')
    Assert-Equal -Actual ($rWrongTok.Stdout.Trim()) -Expected 'false' -Message "Wrong session_token must return false"

    $rUnequal = Invoke-AdbHarness -Arguments @('const-eq', '--a', 'abcd', '--b', 'abc')
    Assert-Equal -Actual ($rUnequal.Stdout.Trim()) -Expected 'false' -Message "constant_time_eq must return false for unequal lengths"
}

# --- F07: Unused Crates & Legacy Asset Cleanup (Negative Guards) ---

Register-E2ETest -Id 'T2-F07-01' -Tier 2 -Feature 'F07' -Name 'Zero residual references to pruned crates in Cargo manifests and Rust src' -Action {
    $root = Get-E2ERepoRoot
    $filesToScan = New-Object System.Collections.ArrayList
    $null = $filesToScan.Add((Join-Path $root 'Cargo.toml'))
    foreach ($f in @(Get-ChildItem -LiteralPath (Join-Path $root 'crates') -Include 'Cargo.toml', '*.rs' -Recurse -File)) {
        $null = $filesToScan.Add($f.FullName)
    }
    foreach ($file in $filesToScan) {
        $txt = [System.IO.File]::ReadAllText($file)
        foreach ($sym in @('phone_mirror_protocol', 'phone_mirror_media', 'phone_mirror_input', 'phone_mirror_transport', 'phone_mirror_session')) {
            Assert-NotContains -Text $txt -Substring $sym -Message ("Residual reference to " + $sym + " in " + $file)
        }
    }
}

Register-E2ETest -Id 'T2-F07-02' -Tier 2 -Feature 'F07' -Name 'Zero orphan phone_mirror_cli references in Cargo manifests and crates' -Action {
    $root = Get-E2ERepoRoot
    $filesToScan = New-Object System.Collections.ArrayList
    $null = $filesToScan.Add((Join-Path $root 'Cargo.toml'))
    foreach ($f in @(Get-ChildItem -LiteralPath (Join-Path $root 'crates') -Include 'Cargo.toml', '*.rs' -Recurse -File)) {
        $null = $filesToScan.Add($f.FullName)
    }
    foreach ($file in $filesToScan) {
        $txt = [System.IO.File]::ReadAllText($file)
        Assert-NotContains -Text $txt -Substring 'phone_mirror_cli' -Message ("Orphan phone_mirror_cli reference in " + $file)
    }
}

Register-E2ETest -Id 'T2-F07-03' -Tier 2 -Feature 'F07' -Name 'assets/scrcpy-server-v3.1 absent on disk and in Git index' -Action {
    $root = Get-E2ERepoRoot
    Assert-True -Condition (-not (Test-Path -LiteralPath (Join-Path $root 'assets\scrcpy-server-v3.1'))) -Message "assets/scrcpy-server-v3.1 must not exist on disk"
    $gitRes = Invoke-NativeCommand -FilePath 'git' -Arguments @('ls-files', 'assets/') -TimeoutSeconds 15
    Assert-Equal -Actual $gitRes.ExitCode -Expected 0 -Message "git ls-files assets/ failed"
    Assert-Equal -Actual ($gitRes.Stdout.Trim()) -Expected '' -Message "git ls-files assets/ must be empty"
}

Register-E2ETest -Id 'T2-F07-04' -Tier 2 -Feature 'F07' -Name 'Zero hardcoded scrcpy-win64-v5.0.1 path in crates/' -Action {
    $root = Get-E2ERepoRoot
    foreach ($f in @(Get-ChildItem -LiteralPath (Join-Path $root 'crates') -Include '*.rs', 'Cargo.toml' -Recurse -File)) {
        $txt = [System.IO.File]::ReadAllText($f.FullName)
        Assert-NotContains -Text $txt -Substring 'scrcpy-win64-v5.0.1' -Message ("Hardcoded scrcpy-win64-v5.0.1 found in " + $f.FullName)
    }
}

Register-E2ETest -Id 'T2-F07-05' -Tier 2 -Feature 'F07' -Name 'Strict workspace clippy (-D warnings) passes with zero warnings' -Action {
    $wsTarget = Join-Path $env:TEMP 'phone_mirror_e2e_ws_target'
    $clippyRes = Invoke-NativeCommand -FilePath 'cargo' -Arguments @('clippy', '--workspace', '--all-targets', '--offline', '--target-dir', $wsTarget, '--', '-D', 'warnings') -TimeoutSeconds 240
    Assert-Equal -Actual $clippyRes.ExitCode -Expected 0 -Message ("Strict workspace clippy failed: " + $clippyRes.Stderr)
}

# --- F08: Player Non-Panicking Startup & scrcpy Discovery (Boundary / Error) ---

Register-E2ETest -Id 'T2-F08-01' -Tier 2 -Feature 'F08' -Name 'Missing scrcpy.exe everywhere returns ERR:NOT_FOUND without panic' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f08_01'
    $emptyDir = Join-Path $tmp 'empty'
    $null = New-Item -ItemType Directory -Path $emptyDir -Force
    $res = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $emptyDir, '--winget-root', $emptyDir, '--path-dir', $emptyDir)
    Assert-Equal -Actual $res.ExitCode -Expected 2 -Message "Missing scrcpy.exe must exit 2 (ERR:NOT_FOUND)"
    Assert-Contains -Text $res.Stdout -Substring 'ERR:NOT_FOUND' -Message "Expected ERR:NOT_FOUND"
}

Register-E2ETest -Id 'T2-F08-02' -Tier 2 -Feature 'F08' -Name 'Non-existent SCRCPY_PATH falls back cleanly' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f08_02'
    $emptyDir = Join-Path $tmp 'empty'
    $validDir = Join-Path $tmp 'valid'
    $null = New-Item -ItemType Directory -Path $emptyDir, $validDir -Force

    $resMiss = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--env-scrcpy', 'Z:\nonexistent_pm\scrcpy.exe', '--exe-dir', $emptyDir)
    Assert-Equal -Actual $resMiss.ExitCode -Expected 2 -Message "Non-existent SCRCPY_PATH alone must exit 2"

    $validExe = Join-Path $validDir 'scrcpy.exe'
    [System.IO.File]::WriteAllText($validExe, 'dummy')
    $resFall = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--env-scrcpy', 'Z:\nonexistent_pm\scrcpy.exe', '--exe-dir', $validDir)
    Assert-Equal -Actual $resFall.ExitCode -Expected 0 -Message "Non-existent SCRCPY_PATH should fall back to valid exe-dir"
    Assert-Equal -Actual ($resFall.Stdout.Trim()) -Expected ("PATH=" + $validExe) -Message "Expected fallback to exe-dir\scrcpy.exe"
}

Register-E2ETest -Id 'T2-F08-03' -Tier 2 -Feature 'F08' -Name 'GUI starts cleanly and stays alive when adb.exe and scrcpy.exe are missing' -Action {
    $freshGui = Get-FreshGuiExe
    $sandbox = New-E2ETempDir -Prefix 't2_f08_03_gui'
    $emptyLocal = Join-Path $sandbox 'empty_local'
    $null = New-Item -ItemType Directory -Path $emptyLocal -Force

    $sandboxGui = Join-Path $sandbox 'phone_mirror_gui.exe'
    Copy-Item -LiteralPath $freshGui -Destination $sandboxGui -Force

    $isoEnv = Get-IsolatedEnv -Overrides @{
        PATH         = ''
        LOCALAPPDATA = $emptyLocal
        ADB_PATH     = ''
        SCRCPY_PATH  = ''
        ANDROID_HOME = ''
    }

    $proc = Start-NativeProcess -FilePath $sandboxGui -WorkingDirectory $sandbox -Environment $isoEnv
    $elapsed = 0
    while ($elapsed -lt 3500) {
        Start-Sleep -Milliseconds 250
        $elapsed += 250
        if ($proc.HasExited) {
            throw ("phone_mirror_gui.exe crashed/exited at " + $elapsed + " ms with exit code " + $proc.ExitCode + " when adb.exe/scrcpy.exe were missing")
        }
    }
    Assert-True -Condition (-not $proc.HasExited) -Message "GUI must survive startup without adb.exe/scrcpy.exe"
}

Register-E2ETest -Id 'T2-F08-04' -Tier 2 -Feature 'F08' -Name 'Missing scrcpy error message does not require winget install' -Action {
    $res = Invoke-PlayerHarness -Arguments @('missing-scrcpy-msg')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "missing-scrcpy-msg must exit 0"
    $msg = $res.Stdout.Trim()
    Assert-True -Condition ($msg.Length -gt 4) -Message "missing_scrcpy_message() must be non-empty"
    Assert-NotContains -Text $msg -Substring 'winget install Genymobile.scrcpy' -Message "Must not mandate manual winget install"

    $root = Get-E2ERepoRoot
    $mainRs = [System.IO.File]::ReadAllText((Join-Path $root 'crates\player\src\main.rs'))
    Assert-NotContains -Text $mainRs -Substring 'winget install Genymobile.scrcpy' -Message "main.rs must not display mandatory winget install prompt"
}

Register-E2ETest -Id 'T2-F08-05' -Tier 2 -Feature 'F08' -Name 'Directory named scrcpy.exe is rejected by is_file() check' -Action {
    $tmp = New-E2ETempDir -Prefix 't2_f08_05'
    $exeDir = Join-Path $tmp 'exe'
    $dirAsScrcpy = Join-Path $exeDir 'scrcpy\scrcpy.exe'
    $null = New-Item -ItemType Directory -Path $dirAsScrcpy -Force
    $res = Invoke-PlayerHarness -Arguments @('resolve-scrcpy', '--exe-dir', $exeDir)
    Assert-Equal -Actual $res.ExitCode -Expected 2 -Message "Directory named scrcpy.exe must be rejected"
    Assert-Contains -Text $res.Stdout -Substring 'ERR:NOT_FOUND' -Message "Expected ERR:NOT_FOUND"
}

# --- F09: Player Mutex Resilience & Dead Code Cleanup (Boundary / Error) ---

Register-E2ETest -Id 'T2-F09-01' -Tier 2 -Feature 'F09' -Name 'Double sequential mutex poisoning recovers cleanly' -Action {
    $res = Invoke-PlayerHarness -Arguments @('mutex-poison', '--panics', '2', '--lines', '3')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("mutex-poison --panics 2 failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'COUNT=5' -Message "Expected 3 initial + 2 panic-thread lines = 5"
}

Register-E2ETest -Id 'T2-F09-02' -Tier 2 -Feature 'F09' -Name 'Large stderr log buffer on poisoned mutex recovers and extracts ERROR' -Action {
    $res = Invoke-PlayerHarness -Arguments @('mutex-poison', '--panics', '1', '--lines', '1200', '--error-tail', 'ERROR: device disconnected')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("mutex-poison large log failed: " + $res.Stderr)
    Assert-Contains -Text $res.Stdout -Substring 'COUNT=1201' -Message "Expected 1201 log lines preserved"
    Assert-Contains -Text $res.Stdout -Substring 'MSG=Erro: device disconnected' -Message "Expected last ERROR line extracted"
}

Register-E2ETest -Id 'T2-F09-03' -Tier 2 -Feature 'F09' -Name 'friendly_error handles empty log with Portuguese fallback' -Action {
    $res = Invoke-PlayerHarness -Arguments @('friendly-error', '--empty')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "friendly-error --empty failed"
    $expectedFallback = "MSG:A conex$([char]0x00E3)o com o celular foi interrompida."
    Assert-Equal -Actual ($res.Stdout.Trim()) -Expected $expectedFallback -Message "Empty log must yield clean fallback message"
}

Register-E2ETest -Id 'T2-F09-04' -Tier 2 -Feature 'F09' -Name 'friendly_error maps unauthorized ADB log to authorization prompt' -Action {
    $res = Invoke-PlayerHarness -Arguments @('friendly-error', '--line', 'INFO: connecting', '--line', 'ERROR: Device is unauthorized')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "friendly-error unauthorized failed"
    $expectedSub = "Autorize a depura$([char]0x00E7)$([char]0x00E3)o"
    Assert-Contains -Text $res.Stdout -Substring $expectedSub -Message "Unauthorized log must prompt user to authorize debugging"
}

Register-E2ETest -Id 'T2-F09-05' -Tier 2 -Feature 'F09' -Name 'Static source guard rejects any .lock().unwrap() or .lock().expect() in production code' -Action {
    $root = Get-E2ERepoRoot
    $rsFiles = @(Get-ChildItem -LiteralPath (Join-Path $root 'crates\player\src') -Filter '*.rs' -Recurse -File)
    foreach ($f in $rsFiles) {
        $txt = [System.IO.File]::ReadAllText($f.FullName)
        $prodTxt = ($txt -split '#\[cfg\(test\)\]')[0]
        Assert-NotMatch -Text $prodTxt -Pattern '\.lock\(\)\s*\.(unwrap|expect)\s*\(' -Message ("Forbidden .lock().unwrap()/expect() in production code of " + $f.Name)
    }
}

# --- F10: Player Wi-Fi Pairing UI, LAN PIN & Auto-Reconnect (Boundary / Security) ---

Register-E2ETest -Id 'T2-F10-01' -Tier 2 -Feature 'F10' -Name 'validate_pair_inputs rejects empty/invalid ip:port or pairing code' -Action {
    $badCases = @(
        @('', '123456'),
        @('192.168.1.50', '123456'),
        @('192.168.1.50:0', '123456'),
        @('192.168.1.50:37123', ''),
        @('192.168.1.50:37123', '12a')
    )
    foreach ($pairCase in $badCases) {
        $res = Invoke-PlayerHarness -Arguments @('validate-pair', '--ip-port', $pairCase[0], '--code', $pairCase[1])
        Assert-Equal -Actual $res.ExitCode -Expected 2 -Message ("Expected ERR:INVALID for pair (" + $pairCase[0] + ", " + $pairCase[1] + ")")
        Assert-Contains -Text $res.Stdout -Substring 'ERR:INVALID:' -Message "Expected ERR:INVALID prefix"
    }
}

Register-E2ETest -Id 'T2-F10-02' -Tier 2 -Feature 'F10' -Name 'validate_companion_pin rejects empty and non-6-digit PINs' -Action {
    foreach ($badPin in @('', '12', '1234567', 'abcdef', '12 345')) {
        $res = Invoke-PlayerHarness -Arguments @('validate-pin', '--pin', $badPin)
        Assert-Equal -Actual $res.ExitCode -Expected 2 -Message ("Expected ERR:INVALID for PIN '" + $badPin + "'")
        Assert-Contains -Text $res.Stdout -Substring 'ERR:INVALID:' -Message "Expected ERR:INVALID prefix"
    }
}

Register-E2ETest -Id 'T2-F10-03' -Tier 2 -Feature 'F10' -Name 'Wrong Companion PIN surfaces AuthFailed error without launching scrcpy' -Action {
    $harness = Get-RustAdbHarnessExe
    $udp = New-Object System.Net.Sockets.UdpClient ((New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse('127.0.0.1'), 0)))
    $proc = $null
    try {
        $port = ([System.Net.IPEndPoint]$udp.Client.LocalEndPoint).Port
        $udp.Client.ReceiveTimeout = 3000
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $harness
        $psi.Arguments = ConvertTo-ProcessArgumentString -Arguments @('auth-request', '--target', "127.0.0.1:$port", '--pin', '482910', '--timeout-ms', '3000')
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        Register-E2ETrackedProcess -Process $proc

        $remote = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Any, 0)
        $bytes = $udp.Receive([ref]$remote)
        $nonce = (([System.Text.Encoding]::UTF8.GetString($bytes)) -split '\|')[2]
        $failBytes = [System.Text.Encoding]::UTF8.GetBytes("PHONEMIRROR_AUTH_FAILED|" + $nonce)
        $null = $udp.Send($failBytes, $failBytes.Length, $remote)

        Assert-True -Condition $proc.WaitForExit(3000) -Message "auth-request should exit immediately on PHONEMIRROR_AUTH_FAILED"
        Assert-Equal -Actual $proc.ExitCode -Expected 3 -Message "Wrong PIN must map to AdbError::AuthFailed (exit 3)"
    } finally {
        $udp.Close()
        Stop-E2EProcessTree -Process $proc
    }

    $root = Get-E2ERepoRoot
    $mainRs = [System.IO.File]::ReadAllText((Join-Path $root 'crates\player\src\main.rs'))
    Assert-Match -Text $mainRs -Pattern '(?s)request_stream_authorization_with_pin\(.{0,500}?Ok\(Err\(e\)\).{0,300}?Msg::Failed.{0,300}?return;' -Message "main.rs must surface auth errors via Msg::Failed and return before launching scrcpy"
}

Register-E2ETest -Id 'T2-F10-04' -Tier 2 -Feature 'F10' -Name 'should_accept_phone_stop rejects spoofed IP, tampered HMAC, and legacy unauthenticated STOP' -Action {
    $tok = '00112233445566778899aabbccddeeff'
    $nonce = 'fedcba9876543210fedcba9876543210'
    $sig = Get-HmacSha256Hex -Key '482910' -Message ("STOP|{0}|{1}" -f $tok, $nonce)
    $validPkt = "PHONEMIRROR_STOP|Pixel|192.168.1.50|{0}|{1}" -f $nonce, $sig

    $rSpoof = Invoke-PlayerHarness -Arguments @('verify-stop', '--packet', $validPkt, '--src-ip', '192.168.1.99', '--target-ip', '192.168.1.50', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual $rSpoof.ExitCode -Expected 2 -Message "Spoofed source IP must be rejected"
    Assert-Equal -Actual ($rSpoof.Stdout.Trim()) -Expected 'ACCEPTED=false' -Message "ACCEPTED=false expected for spoofed IP"

    $badSig = $sig.Substring(0, $sig.Length - 1) + $(if ($sig.EndsWith('0')) { '1' } else { '0' })
    $badPkt = "PHONEMIRROR_STOP|Pixel|192.168.1.50|{0}|{1}" -f $nonce, $badSig
    $rBad = Invoke-PlayerHarness -Arguments @('verify-stop', '--packet', $badPkt, '--src-ip', '192.168.1.50', '--target-ip', '192.168.1.50', '--pin', '482910', '--token', $tok)
    Assert-Equal -Actual $rBad.ExitCode -Expected 2 -Message "Tampered HMAC must be rejected"
    Assert-Equal -Actual ($rBad.Stdout.Trim()) -Expected 'ACCEPTED=false' -Message "ACCEPTED=false expected for tampered HMAC"

    $rLegacy = Invoke-PlayerHarness -Arguments @('verify-stop', '--packet', 'PHONEMIRROR_STOP', '--src-ip', '192.168.1.50')
    Assert-Equal -Actual $rLegacy.ExitCode -Expected 2 -Message "Unauthenticated legacy STOP without session must be rejected"
    Assert-Equal -Actual ($rLegacy.Stdout.Trim()) -Expected 'ACCEPTED=false' -Message "ACCEPTED=false expected without active session"
}

Register-E2ETest -Id 'T2-F10-05' -Tier 2 -Feature 'F10' -Name 'Auto-reconnect stops at retry cap and cancels immediately on user or phone stop' -Action {
    $rCap = Invoke-PlayerHarness -Arguments @('reconnect', '--exits', '1,1,1,1,1', '--max-retries', '3')
    Assert-Equal -Actual $rCap.ExitCode -Expected 0 -Message "reconnect cap test failed"
    Assert-Contains -Text $rCap.Stdout -Substring 'ATTEMPTS=3' -Message "Must stop at max_retries=3"
    Assert-Contains -Text $rCap.Stdout -Substring 'STOPPED_REASON=cap' -Message "Expected STOPPED_REASON=cap"

    $rUser = Invoke-PlayerHarness -Arguments @('reconnect', '--exits', '1,1,1', '--max-retries', '5', '--user-stop-after', '1')
    Assert-Equal -Actual $rUser.ExitCode -Expected 0 -Message "reconnect user stop test failed"
    Assert-Contains -Text $rUser.Stdout -Substring 'ATTEMPTS=1' -Message "User stop must halt further attempts"
    Assert-Contains -Text $rUser.Stdout -Substring 'STOPPED_REASON=user' -Message "Expected STOPPED_REASON=user"

    $rPhone = Invoke-PlayerHarness -Arguments @('reconnect', '--exits', '1,1,1', '--max-retries', '5', '--phone-stop-after', '1')
    Assert-Equal -Actual $rPhone.ExitCode -Expected 0 -Message "reconnect phone stop test failed"
    Assert-Contains -Text $rPhone.Stdout -Substring 'ATTEMPTS=1' -Message "Phone stop must halt further attempts"
    Assert-Contains -Text $rPhone.Stdout -Substring 'STOPPED_REASON=phone' -Message "Expected STOPPED_REASON=phone"
}

# --- F11: Player Media & Profile Controls (Boundary / Edge) ---

Register-E2ETest -Id 'T2-F11-01' -Tier 2 -Feature 'F11' -Name 'Disabled recording or blank record_path never emits broken empty --record=' -Action {
    $resOff = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false', '--record-enabled', 'false', '--record', '')
    Assert-Equal -Actual $resOff.ExitCode -Expected 0 -Message "build-scrcpy-args failed when record_enabled=false"
    Assert-NotContains -Text $resOff.Stdout -Substring 'ARG:--record' -Message "record_enabled=false must omit --record even with empty record_path"

    foreach ($rec in @('', '   ')) {
        $resOn = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false', '--record-enabled', 'true', '--record', $rec)
        Assert-Equal -Actual $resOn.ExitCode -Expected 0 -Message "build-scrcpy-args failed on blank record path"
        $recLines = @($resOn.Stdout -split "`r?`n" | Where-Object { $_ -like 'ARG:--record=*' })
        Assert-Equal -Actual $recLines.Count -Expected 1 -Message "Expected 1 normalized --record= arg when record_enabled=true"
        Assert-Match -Text $recLines[0] -Pattern '^ARG:--record=.+\.mp4$' -Message "Blank record_path must normalize to a non-empty .mp4 file path, never empty --record="
    }
}

Register-E2ETest -Id 'T2-F11-02' -Tier 2 -Feature 'F11' -Name 'Spaces and parentheses in record_path preserved as single argument' -Action {
    $recPath = 'C:\My Videos\clip (1).mp4'
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false', '--record', $recPath)
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "build-scrcpy-args failed on spaced record path"
    $lines = @($res.Stdout -split "`r?`n" | Where-Object { $_ -like 'ARG:--record=*' })
    Assert-Equal -Actual $lines.Count -Expected 1 -Message "Must emit exactly 1 --record= arg"
    Assert-Equal -Actual $lines[0] -Expected ("ARG:--record=" + $recPath) -Message "Spaces and special chars in record_path must stay in one discrete arg"
}

Register-E2ETest -Id 'T2-F11-03' -Tier 2 -Feature 'F11' -Name 'Audio ON omits --no-audio' -Action {
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "build-scrcpy-args failed"
    Assert-NotContains -Text $res.Stdout -Substring 'ARG:--no-audio' -Message "audio=true must not emit --no-audio"
}

Register-E2ETest -Id 'T2-F11-04' -Tier 2 -Feature 'F11' -Name 'screen_off=false omits --turn-screen-off' -Action {
    $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', 'h264', '--audio', 'true', '--screen-off', 'false')
    Assert-Equal -Actual $res.ExitCode -Expected 0 -Message "build-scrcpy-args failed"
    Assert-NotContains -Text $res.Stdout -Substring 'ARG:--turn-screen-off' -Message "screen-off=false must not emit --turn-screen-off"
}

Register-E2ETest -Id 'T2-F11-05' -Tier 2 -Feature 'F11' -Name 'Non-H264 codecs emit exactly one --video-codec flag' -Action {
    foreach ($c in @('h265', 'av1')) {
        $res = Invoke-PlayerHarness -Arguments @('build-scrcpy-args', '--serial', 'usb123', '--profile', 'produtividade', '--codec', $c, '--audio', 'true', '--screen-off', 'false')
        Assert-Equal -Actual $res.ExitCode -Expected 0 -Message ("build-scrcpy-args failed for " + $c)
        $codecLines = @($res.Stdout -split "`r?`n" | Where-Object { $_ -like 'ARG:--video-codec=*' })
        Assert-Equal -Actual $codecLines.Count -Expected 1 -Message ("Expected exactly 1 --video-codec flag for " + $c)
        Assert-Equal -Actual $codecLines[0] -Expected ("ARG:--video-codec=" + $c) -Message ("Unexpected codec arg for " + $c)
    }
}
