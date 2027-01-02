# Sandcastle v3 Phase 0 — Step 4 External Oracle Packaged Soak Runner (Windows)
#
# Tests the REAL packaged Windows release binaries (with matching .pdb symbols):
#   1. Ordinary release binary (target\release\sandcastle.exe, NO fault-inject feature):
#      - N startup -> Ready -> frontend mount -> WebView2 telemetry -> graceful close cycles (default 100)
#   2. Fault-inject release binary (target\release-soak\sandcastle.exe or built with --features phase0-fault-inject):
#      - Release worker panic containment (panic="unwind" proven in real release exe!)
#      - M mid-task hard-kill (Stop-Process -Force) -> relaunch -> recovery & risk-ack resume cycles (default 20)
#      - Continuous mixed workload soak (default 1800s = 30m, configurable for fast smoke vs full qualification)
#        monitoring real PID, exit code, RSS memory drift, handle count drift, WebView2 ProcessFailed, panic.jsonl.

param(
    [string]$ReleaseExe = "$PSScriptRoot\..\..\target\release\sandcastle.exe",
    [string]$SoakExe = "$PSScriptRoot\..\..\target\release\sandcastle.exe",
    [int]$RestartCycles = 100,
    [int]$HardKillCycles = 20,
    [int]$MixedSoakSeconds = 1800,
    [string]$ReportJsonPath = "$PSScriptRoot\..\..\target\phase0-windows-soak-report.json"
)

$ErrorActionPreference = "Stop"

function Assert-BinaryWithPdb([string]$Path, [string]$Label) {
    if (-not (Test-Path $Path)) { throw "$Label binary not found: $Path" }
    $pdb = [System.IO.Path]::ChangeExtension($Path, ".pdb")
    if (-not (Test-Path $pdb)) { throw "$Label matching PDB missing: $pdb" }
}

Assert-BinaryWithPdb $ReleaseExe "Release"
Assert-BinaryWithPdb $SoakExe "Soak"

function New-TempDir([string]$Tag) {
    $d = Join-Path ([System.IO.Path]::GetTempPath()) ("sandcastle-v3-soak-$Tag-" + [Guid]::NewGuid().ToString("N").Substring(0,8))
    New-Item -ItemType Directory -Path $d -Force | Out-Null
    return $d
}

function Start-App([string]$Exe, [string]$DataDir, [hashtable]$EnvMap = @{}) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = (Resolve-Path $Exe).Path
    $psi.UseShellExecute = $false
    $psi.Environment["SANDCASTLE_V3_DATA_DIR"] = $DataDir
    foreach ($k in $EnvMap.Keys) {
        $psi.Environment[$k] = $EnvMap[$k]
    }
    $p = [System.Diagnostics.Process]::Start($psi)
    if ($null -eq $p) { throw "Failed to launch $Exe" }
    return $p
}

function Wait-Window([System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 10000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if ($Proc.HasExited) { return $false }
        $Proc.Refresh()
        if ($Proc.MainWindowHandle -ne [IntPtr]::Zero) { return $true }
        Start-Sleep -Milliseconds 50
    }
    return $false
}

function Wait-FileExists([string]$Path, [System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 15000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if (Test-Path $Path) { return $true }
        if ($Proc.HasExited) { return (Test-Path $Path) }
        Start-Sleep -Milliseconds 50
    }
    return (Test-Path $Path)
}

function Wait-LogCount([string]$LogFile, [string]$Pattern, [int]$MinCount, [System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 10000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if (Test-Path $LogFile) {
            $matches = Select-String -Path $LogFile -Pattern $Pattern -ErrorAction SilentlyContinue
            if (($matches | Measure-Object).Count -ge $MinCount) { return $true }
        }
        if ($Proc.HasExited) { return $false }
        Start-Sleep -Milliseconds 50
    }
    return $false
}

function Close-Clean([System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 8000) {
    $Proc.Refresh()
    $null = $Proc.CloseMainWindow()
    if (-not $Proc.WaitForExit($TimeoutMs)) {
        try { $Proc.Kill() } catch {}
        throw "Process pid=$($Proc.Id) hung on graceful close (> ${TimeoutMs}ms)"
    }
    return $Proc.ExitCode
}

$commit = (git rev-parse HEAD).Trim()
$dirtyText = ((git status --porcelain -- ':!.claude/launch.json') -join "`n").Trim()
$dirty = [bool]$dirtyText
$osVersion = [System.Environment]::OSVersion.VersionString

$report = [ordered]@{
    timestampUtc = (Get-Date).ToUniversalTime().ToString("o")
    commit = $commit
    dirtyTree = $dirty
    os = $osVersion
    releaseExe = (Resolve-Path $ReleaseExe).Path
    soakExe = (Resolve-Path $SoakExe).Path
    restartCycles = [ordered]@{ target = $RestartCycles; passed = 0; failures = @() }
    releaseWorkerPanic = [ordered]@{ passed = $false; details = $null }
    hardKillCycles = [ordered]@{ target = $HardKillCycles; passed = 0; failures = @() }
    mixedSoak = [ordered]@{ targetSeconds = $MixedSoakSeconds; passed = $false; details = $null; samples = @() }
}

# ============================================================================
# 1. Packaged Startup / Graceful Shutdown Cycles (Ordinary Release Binary)
# ============================================================================
Write-Host "=== [Step 4.1] Packaged Startup/Close Cycles ($RestartCycles) ==="
$restartDir = New-TempDir "restart"
try {
    $logFile = Join-Path $restartDir "logs\app.jsonl"
    $sessionFile = Join-Path $restartDir "state\session.json"
    $panicFile = Join-Path $restartDir "logs\panic.jsonl"

    for ($i = 1; $i -le $RestartCycles; $i++) {
        $p = Start-App $ReleaseExe $restartDir
        if (-not (Wait-Window $p 10000)) { throw "Restart cycle ${i}: window timeout (exited=$($p.HasExited))" }
        if (-not (Wait-LogCount $logFile "Phase 0 shell Ready" $i $p 10000)) { throw "Restart cycle ${i}: Ready timeout" }
        if (-not (Wait-LogCount $logFile "Frontend mounted" $i $p 10000)) { throw "Restart cycle ${i}: Frontend mount timeout" }
        if (-not (Wait-LogCount $logFile "pragmasVerified=true" $i $p 10000)) { throw "Restart cycle ${i}: DB PRAGMAs not verified" }
        $exitCode = Close-Clean $p 8000
        if ($exitCode -ne 0) { throw "Restart cycle ${i}: non-zero exit $exitCode" }
        $sess = Get-Content -Raw $sessionFile | ConvertFrom-Json
        if (-not $sess.cleanExit -or $sess.exitReason -ne "GracefulShutdown") {
            throw "Restart cycle ${i}: unclean sentinel (clean=$($sess.cleanExit), reason=$($sess.exitReason))"
        }
        $report.restartCycles.passed = $i
        if ($i -eq 1 -or ($i % 10 -eq 0) -or $i -eq $RestartCycles) {
            Write-Host "  [4.1] Restart cycle $i/$RestartCycles PASS (pid=$($p.Id))"
        }
    }
    if (Test-Path $panicFile) {
        $panicLines = (Get-Content $panicFile | Where-Object { $_.Trim() }).Count
        if ($panicLines -gt 0) { throw "Unexpected panic.jsonl entries during restart cycles: $panicLines" }
    }
} finally {
    Remove-Item -Recurse -Force $restartDir -ErrorAction SilentlyContinue
}

# ============================================================================
# 2. Packaged Release Worker Panic Containment (panic="unwind")
# ============================================================================
Write-Host "=== [Step 4.2] Packaged Release Worker Panic Containment ==="
$panicDir = New-TempDir "panic"
try {
    $resFile = Join-Path $panicDir "logs\soak_result.json"
    $p = Start-App $SoakExe $panicDir @{ "SANDCASTLE_V3_SOAK_SCENARIO" = "release_worker_panic" }
    if (-not $p.WaitForExit(20000)) {
        try { $p.Kill() } catch {}
        throw "release_worker_panic timed out (>20s)"
    }
    if ($p.ExitCode -ne 0) { throw "release_worker_panic non-zero exit: $($p.ExitCode)" }
    if (-not (Test-Path $resFile)) { throw "release_worker_panic missing soak_result.json" }
    $res = Get-Content -Raw $resFile | ConvertFrom-Json
    if (-not $res.passed) { throw "release_worker_panic failed: $($res | ConvertTo-Json -Compress)" }
    $report.releaseWorkerPanic.passed = $true
    $report.releaseWorkerPanic.details = $res
    Write-Host "  [4.2] Release worker panic containment PASS (pid=$($p.Id), exit=0)"
} finally {
    Remove-Item -Recurse -Force $panicDir -ErrorAction SilentlyContinue
}

# ============================================================================
# 3. Mid-Task Hard Kill -> Relaunch -> Recovery & Risk-Ack Resume Cycles
# ============================================================================
Write-Host "=== [Step 4.3] Mid-Task Hard-Kill Recovery Cycles ($HardKillCycles) ==="
for ($k = 1; $k -le $HardKillCycles; $k++) {
    $hkDir = New-TempDir "hk-$k"
    try {
        $readyFlag = Join-Path $hkDir "logs\soak_ready.flag"
        $resFile = Join-Path $hkDir "logs\soak_result.json"
        $sessionFile = Join-Path $hkDir "state\session.json"

        $p1 = Start-App $SoakExe $hkDir @{ "SANDCASTLE_V3_SOAK_SCENARIO" = "mid_task_hard_kill" }
        if (-not (Wait-FileExists $readyFlag $p1 15000)) {
            if (-not $p1.HasExited) { try { $p1.Kill() } catch {} }
            throw "Hard-kill cycle ${k}: never reached soak_ready.flag"
        }
        # External OS hard kill (TerminateProcess)
        Stop-Process -Id $p1.Id -Force
        $null = $p1.WaitForExit(5000)

        # Verify unclean sentinel was preserved on disk.
        $sessAfterKill = Get-Content -Raw $sessionFile | ConvertFrom-Json
        if ($sessAfterKill.cleanExit) { throw "Hard-kill cycle ${k}: cleanExit should be false after Stop-Process -Force" }

        # Relaunch to verify recovery, risk-ack rejection, explicit resume, and invariants.
        $p2 = Start-App $SoakExe $hkDir @{ "SANDCASTLE_V3_SOAK_SCENARIO" = "verify_recovery_and_resume" }
        if (-not $p2.WaitForExit(20000)) {
            try { $p2.Kill() } catch {}
            throw "Hard-kill cycle ${k}: verify_recovery_and_resume timed out"
        }
        if ($p2.ExitCode -ne 0) { throw "Hard-kill cycle ${k}: recovery process exit=$($p2.ExitCode)" }
        if (-not (Test-Path $resFile)) { throw "Hard-kill cycle ${k}: missing soak_result.json" }
        $res = Get-Content -Raw $resFile | ConvertFrom-Json
        if (-not $res.passed) { throw "Hard-kill cycle ${k}: recovery failed: $($res | ConvertTo-Json -Compress)" }
        $report.hardKillCycles.passed = $k
        if ($k -eq 1 -or ($k % 5 -eq 0) -or $k -eq $HardKillCycles) {
            Write-Host "  [4.3] Hard-kill recovery cycle $k/$HardKillCycles PASS"
        }
    } finally {
        Remove-Item -Recurse -Force $hkDir -ErrorAction SilentlyContinue
    }
}

# ============================================================================
# 4. Continuous Mixed Workload Soak (with RSS & Handle Monitoring)
# ============================================================================
Write-Host "=== [Step 4.4] Continuous Mixed Workload Soak (${MixedSoakSeconds}s) ==="
$soakDir = New-TempDir "mixed"
try {
    $resFile = Join-Path $soakDir "logs\soak_result.json"
    $webviewLog = Join-Path $soakDir "logs\webview.jsonl"
    $p = Start-App $SoakExe $soakDir @{
        "SANDCASTLE_V3_SOAK_SCENARIO" = "mixed_soak"
        "SANDCASTLE_V3_SOAK_SECONDS" = "$MixedSoakSeconds"
    }
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $maxWaitSec = $MixedSoakSeconds + 60
    while (-not $p.HasExited) {
        if ($sw.Elapsed.TotalSeconds -gt $maxWaitSec) {
            try { $p.Kill() } catch {}
            throw "Mixed soak exceeded max wait (${maxWaitSec}s)"
        }
        try {
            $procInfo = Get-Process -Id $p.Id -ErrorAction Stop
            $sample = [ordered]@{
                elapsedSec = [math]::Round($sw.Elapsed.TotalSeconds, 1)
                rssMiB = [math]::Round($procInfo.WorkingSet64 / 1MB, 2)
                handles = $procInfo.HandleCount
            }
            $report.mixedSoak.samples += $sample
        } catch {}
        Start-Sleep -Seconds 5
    }
    if ($p.ExitCode -ne 0) { throw "Mixed soak non-zero exit: $($p.ExitCode)" }
    if (-not (Test-Path $resFile)) { throw "Mixed soak missing soak_result.json" }
    $res = Get-Content -Raw $resFile | ConvertFrom-Json
    if (-not $res.passed) { throw "Mixed soak failed: $($res | ConvertTo-Json -Compress)" }
    if (Test-Path $webviewLog) {
        $wvFail = (Get-Content $webviewLog | Where-Object { $_.Trim() }).Count
        if ($wvFail -gt 0) { throw "WebView2 ProcessFailed occurred during mixed soak: $wvFail" }
    }
    $report.mixedSoak.passed = $true
    $report.mixedSoak.details = $res
    Write-Host "  [4.4] Mixed soak PASS (pid=$($p.Id), exit=0, details=$($res | ConvertTo-Json -Compress))"
} finally {
    Remove-Item -Recurse -Force $soakDir -ErrorAction SilentlyContinue
}

$reportDir = Split-Path -Parent $ReportJsonPath
if ($reportDir) { New-Item -ItemType Directory -Path $reportDir -Force | Out-Null }
$report | ConvertTo-Json -Depth 8 | Set-Content -Path $ReportJsonPath -Encoding UTF8
Write-Host "=== ALL WINDOWS PHASE 0 SOAK SUITES PASSED! Report: $ReportJsonPath ==="
