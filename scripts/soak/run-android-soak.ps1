# Sandcastle v3 Phase 0 — Android Real-Device External Oracle Soak Runner (ADB)
#
# Distinguishes:
#   1. Packaged launch / exit cycles (default 100)
#   2. Background/Foreground (Suspended/Resumed) without process death
#   3. Activity recreation (config change) without process death -> 0 duplicate manager/recovery
#   4. Packaged release worker panic containment (panic="unwind" on arm64-v8a)
#   5. Confirmed process death (am force-stop) mid-task hard-kill -> recovery & risk-ack resume (default 20)
#   6. Continuous mixed workload soak (default 1800s = 30m, configurable) with dumpsys meminfo & logcat capture

param(
    [string]$ReleaseApk = "$PSScriptRoot\..\..\target\phase0-android-release\app-arm64-release.apk",
    [string]$SoakApk = "$PSScriptRoot\..\..\target\phase0-android-soak\app-arm64-release.apk",
    [int]$RestartCycles = 100,
    [int]$HardKillCycles = 20,
    [int]$MixedSoakSeconds = 1800,
    [string]$ReportJsonPath = "$PSScriptRoot\..\..\target\phase0-android-soak-report.json"
)

$ErrorActionPreference = "Stop"

$pkg = "com.dilly311.sandcastle.v3"
$activity = "$pkg/.MainActivity"
$extBase = "/sdcard/Android/data/$pkg/files/runs"

function Invoke-Adb([string[]]$AdbArgs) {
    $r = Try-Adb $AdbArgs
    if ($r.Code -ne 0) {
        throw "adb $($AdbArgs -join ' ') failed ($($r.Code)): $($r.Out)"
    }
    return $r.Out
}

function Try-Adb([string[]]$AdbArgs) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $out = & adb @AdbArgs 2>&1
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prev
    }
    return @{ Code = $code; Out = ($out -join "`n") }
}

function Get-AppPid() {
    $r = Try-Adb @("shell", "pidof", $pkg)
    $txt = $r.Out.Trim()
    if ($r.Code -eq 0 -and $txt -match '^\d+') {
        return [int]($txt -split '\s+')[0]
    }
    return $null
}

function Read-DeviceFile([string]$RemotePath) {
    $r = Try-Adb @("shell", "cat", $RemotePath)
    if ($r.Code -eq 0 -and -not ($r.Out -match "No such file")) {
        return $r.Out
    }
    return $null
}

function Wait-DevicePattern([string]$RemotePath, [string]$Pattern, [int]$MinCount = 1, [int]$TimeoutMs = 15000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        $content = Read-DeviceFile $RemotePath
        if ($content) {
            $m = [regex]::Matches($content, $Pattern)
            if ($m.Count -ge $MinCount) { return $true }
        }
        Start-Sleep -Milliseconds 150
    }
    return $false
}

function Wait-DeviceJson([string]$RemotePath, [int]$TimeoutMs = 30000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        $content = Read-DeviceFile $RemotePath
        if ($content -and $content.Trim().StartsWith("{")) {
            try { return ($content | ConvertFrom-Json) } catch {}
        }
        Start-Sleep -Milliseconds 200
    }
    return $null
}

function Force-Stop-Confirmed() {
    $null = Invoke-Adb @("shell", "am", "force-stop", $pkg)
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt 5000) {
        if ($null -eq (Get-AppPid)) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "Process $pkg still alive after am force-stop"
}

function Clean-RunDir([string]$Subdir) {
    $null = Try-Adb @("shell", "rm", "-rf", "$extBase/$Subdir")
}

function Keep-ScreenAwake() {
    $null = Try-Adb @("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    $null = Try-Adb @("shell", "wm", "dismiss-keyguard")
}

if (-not (Test-Path $ReleaseApk)) { throw "Release APK not found: $ReleaseApk" }
if (-not (Test-Path $SoakApk)) { throw "Soak APK not found: $SoakApk" }

$deviceModel = (Invoke-Adb @("shell", "getprop", "ro.product.model")).Trim()
$androidRel = (Invoke-Adb @("shell", "getprop", "ro.build.version.release")).Trim()
$androidSdk = (Invoke-Adb @("shell", "getprop", "ro.build.version.sdk")).Trim()
$commit = (git rev-parse HEAD).Trim()

Write-Host "[ANDROID] Target device: $deviceModel (Android $androidRel / API $androidSdk)"
$null = Try-Adb @("shell", "svc", "power", "stayon", "usb")
Keep-ScreenAwake
try {

$report = [ordered]@{
    timestampUtc = (Get-Date).ToUniversalTime().ToString("o")
    commit = $commit
    device = [ordered]@{ model = $deviceModel; androidRelease = $androidRel; apiLevel = [int]$androidSdk }
    restartCycles = [ordered]@{ target = $RestartCycles; passed = 0 }
    bgFgTest = [ordered]@{ passed = $false; details = $null }
    activityRecreationTest = [ordered]@{ passed = $false; details = $null }
    releaseWorkerPanic = [ordered]@{ passed = $false; details = $null }
    hardKillCycles = [ordered]@{ target = $HardKillCycles; passed = 0 }
    mixedSoak = [ordered]@{ targetSeconds = $MixedSoakSeconds; passed = $false; details = $null; samples = @() }
}

# ============================================================================
# 1. Ordinary Release APK: Startup/Exit, Background/Foreground, Activity Recreation
# ============================================================================
Write-Host "=== [Android 1] Installing ordinary release APK ==="
$null = Invoke-Adb @("install", "-r", (Resolve-Path $ReleaseApk).Path)
$null = Invoke-Adb @("shell", "pm", "clear", $pkg)

Write-Host "=== [Android 1A] Startup/Exit Cycles ($RestartCycles) ==="
$restartSub = "restart-" + [Guid]::NewGuid().ToString("N").Substring(0,6)
Clean-RunDir $restartSub
$appLog = "$extBase/$restartSub/logs/app.jsonl"
for ($i = 1; $i -le $RestartCycles; $i++) {
    $null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity, "--es", "data_subdir", $restartSub)
    if (-not (Wait-DevicePattern $appLog "Phase 0 shell Ready" $i 15000)) { throw "Android restart ${i}: Ready timeout" }
    if (-not (Wait-DevicePattern $appLog "Frontend mounted" $i 15000)) { throw "Android restart ${i}: Frontend mount timeout" }
    if (-not (Wait-DevicePattern $appLog "pragmasVerified=true" $i 15000)) { throw "Android restart ${i}: DB PRAGMAs not verified" }
    Force-Stop-Confirmed
    $report.restartCycles.passed = $i
    if ($i -eq 1 -or ($i % 10 -eq 0) -or $i -eq $RestartCycles) {
        Write-Host "  [Android 1A] Restart cycle $i/$RestartCycles PASS"
    }
}

Write-Host "=== [Android 1B] Background/Foreground & Activity Recreation (No Process Death) ==="
$lifeSub = "life-" + [Guid]::NewGuid().ToString("N").Substring(0,6)
Clean-RunDir $lifeSub
$lifeAppLog = "$extBase/$lifeSub/logs/app.jsonl"
$lifeKtLog = "$extBase/$lifeSub/logs/android_lifecycle.jsonl"
$null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity, "--es", "data_subdir", $lifeSub)
if (-not (Wait-DevicePattern $lifeAppLog "Phase 0 shell Ready" 1 15000)) { throw "Lifecycle test: Ready timeout" }
$pid1 = Get-AppPid
if ($null -eq $pid1) { throw "Lifecycle test: could not read PID" }

# Background (Home) -> Foreground
$null = Invoke-Adb @("shell", "input", "keyevent", "KEYCODE_HOME")
Start-Sleep -Seconds 2
if (-not (Wait-DevicePattern $lifeKtLog '"event":"onPause"' 1 10000)) { throw "BG/FG test: onPause missing" }
$null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity)
Start-Sleep -Seconds 2
$pid2 = Get-AppPid
if ($pid1 -ne $pid2) { throw "BG/FG test: unexpected process death ($pid1 -> $pid2)" }
if (-not (Wait-DevicePattern $lifeKtLog '"event":"onResume"' 2 10000)) { throw "BG/FG test: second onResume missing" }
$readyCountAfterBg = ([regex]::Matches((Read-DeviceFile $lifeAppLog), "Phase 0 shell Ready")).Count
if ($readyCountAfterBg -ne 1) { throw "BG/FG test: duplicate init detected (Ready count=$readyCountAfterBg)" }
$report.bgFgTest.passed = $true
$report.bgFgTest.details = [ordered]@{ pidBefore = $pid1; pidAfter = $pid2; readyCount = $readyCountAfterBg }
Write-Host "  [Android 1B] Background/Foreground PASS (same pid=$pid1, readyCount=1)"

# Real Activity recreation WITHOUT process death via config change (font_scale is NOT in android:configChanges)
Keep-ScreenAwake
$origFontScale = (Invoke-Adb @("shell", "settings", "get", "system", "font_scale")).Trim()
$altFontScale = if ($origFontScale -eq "1.0" -or $origFontScale -eq "1") { "1.15" } else { "1.0" }
try {
    $null = Invoke-Adb @("shell", "settings", "put", "system", "font_scale", $altFontScale)
    $null = Wait-DevicePattern $lifeKtLog '"isChangingConfigurations":true' 1 8000
    $null = Wait-DevicePattern $lifeAppLog "Frontend mounted" 2 8000
    $pid3 = Get-AppPid
    $ktText = Read-DeviceFile $lifeKtLog
    $appText = Read-DeviceFile $lifeAppLog
    $readyCountAfterRec = ([regex]::Matches($appText, "Phase 0 shell Ready")).Count
    $mountCountAfterRec = ([regex]::Matches($appText, "Frontend mounted")).Count
    $actIds = @([regex]::Matches($ktText, '"activityInstanceId":"([^"]+)"') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique)
    $configDestroyObserved = $ktText -match '"event":"onDestroy"[^\r\n]*"isChangingConfigurations":true'
} finally {
    if ($origFontScale -and $origFontScale -ne "null") {
        $null = Try-Adb @("shell", "settings", "put", "system", "font_scale", $origFontScale)
    } else {
        $null = Try-Adb @("shell", "settings", "delete", "system", "font_scale")
    }
    Start-Sleep -Seconds 1
}
if ($pid1 -ne $pid3) { throw "Activity recreation test: process restarted ($pid1 -> $pid3)" }
if ($actIds.Count -lt 2) { throw "Activity recreation test: expected >=2 distinct Activity instances, got $($actIds.Count)" }
if (-not $configDestroyObserved) { throw "Activity recreation test: expected onDestroy with isChangingConfigurations=true" }
if ($readyCountAfterRec -ne 1) { throw "Activity recreation triggered duplicate TaskManager init (readyCount=$readyCountAfterRec)" }
if ($mountCountAfterRec -lt 2) { throw "Activity recreation test: expected >=2 frontend mounts, got $mountCountAfterRec" }
$exitInfoText = Read-DeviceFile "$extBase/$lifeSub/logs/android_exit_info.jsonl"
$exitInfoLines = @($exitInfoText -split "`r?`n" | Where-Object { $_.Trim() -ne "" })
$report.activityRecreationTest.passed = $true
$report.activityRecreationTest.details = [ordered]@{
    pid = $pid3
    distinctActivityIds = $actIds.Count
    configChangeDestroyObserved = $configDestroyObserved
    readyCount = $readyCountAfterRec
    frontendMountCount = $mountCountAfterRec
    applicationExitInfoEntries = $exitInfoLines.Count
}
Write-Host "  [Android 1B] Activity recreation PASS (same pid=$pid3, distinctActivityIds=$($actIds.Count), readyCount=1, mounts=$mountCountAfterRec, exitInfo=$($exitInfoLines.Count))"
Force-Stop-Confirmed

# ============================================================================
# 2. Fault-Inject Release APK: Worker Panic, 20x Hard-Kill Recovery, Mixed Soak
# ============================================================================
Write-Host "=== [Android 2] Installing phase0-fault-inject release APK ==="
$null = Invoke-Adb @("install", "-r", (Resolve-Path $SoakApk).Path)
$null = Invoke-Adb @("shell", "pm", "clear", $pkg)

Write-Host "=== [Android 2A] Release Worker Panic Containment ==="
$panicSub = "panic-" + [Guid]::NewGuid().ToString("N").Substring(0,6)
Clean-RunDir $panicSub
$null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity, "--es", "data_subdir", $panicSub, "--es", "soak_scenario", "release_worker_panic")
$panicRes = Wait-DeviceJson "$extBase/$panicSub/logs/soak_result.json" 30000
if ($null -eq $panicRes -or -not $panicRes.passed) {
    throw "Android release_worker_panic failed: $($panicRes | ConvertTo-Json -Compress)"
}
$report.releaseWorkerPanic.passed = $true
$report.releaseWorkerPanic.details = $panicRes
Write-Host "  [Android 2A] Release worker panic containment PASS"
Force-Stop-Confirmed

Write-Host "=== [Android 2B] Mid-Task Confirmed Process Death Recovery ($HardKillCycles) ==="
for ($k = 1; $k -le $HardKillCycles; $k++) {
    $hkSub = "hk-$k-" + [Guid]::NewGuid().ToString("N").Substring(0,6)
    Clean-RunDir $hkSub
    $null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity, "--es", "data_subdir", $hkSub, "--es", "soak_scenario", "mid_task_hard_kill")
    $readyFlag = Wait-DeviceJson "$extBase/$hkSub/logs/soak_ready.flag" 20000
    if ($null -eq $readyFlag) { throw "Android hard-kill ${k}: soak_ready.flag timeout" }
    Force-Stop-Confirmed

    $sessAfterKill = Wait-DeviceJson "$extBase/$hkSub/state/session.json" 5000
    if ($null -eq $sessAfterKill -or $sessAfterKill.cleanExit) {
        throw "Android hard-kill ${k}: expected cleanExit=false after force-stop"
    }

    $null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity, "--es", "data_subdir", $hkSub, "--es", "soak_scenario", "verify_recovery_and_resume")
    $recRes = Wait-DeviceJson "$extBase/$hkSub/logs/soak_result.json" 30000
    if ($null -eq $recRes -or -not $recRes.passed) {
        throw "Android hard-kill ${k}: recovery failed: $($recRes | ConvertTo-Json -Compress)"
    }
    Force-Stop-Confirmed
    $report.hardKillCycles.passed = $k
    if ($k -eq 1 -or ($k % 5 -eq 0) -or $k -eq $HardKillCycles) {
        Write-Host "  [Android 2B] Hard-kill recovery cycle $k/$HardKillCycles PASS"
    }
}

Write-Host "=== [Android 2C] Continuous Mixed Workload Soak (${MixedSoakSeconds}s) ==="
$mixSub = "mixed-" + [Guid]::NewGuid().ToString("N").Substring(0,6)
Clean-RunDir $mixSub
$null = Invoke-Adb @("logcat", "-c")
$null = Try-Adb @("shell", "svc", "power", "stayon", "usb")
Keep-ScreenAwake
try {
    $null = Invoke-Adb @("shell", "am", "start", "-W", "-n", $activity, "--es", "data_subdir", $mixSub, "--es", "soak_scenario", "mixed_soak", "--ei", "soak_seconds", "$MixedSoakSeconds")
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $mixRes = $null
    $maxWait = $MixedSoakSeconds + 180
    $lastPrint = -60
    while ($sw.Elapsed.TotalSeconds -lt $maxWait) {
        $mixRes = Wait-DeviceJson "$extBase/$mixSub/logs/soak_result.json" 500
        if ($null -ne $mixRes) { break }
        $curPid = Get-AppPid
        if ($null -eq $curPid) {
            $mixRes = Wait-DeviceJson "$extBase/$mixSub/logs/soak_result.json" 2000
            if ($null -ne $mixRes) { break }
            throw "Android mixed soak process died unexpectedly at t=$([math]::Round($sw.Elapsed.TotalSeconds,1))s"
        }
        $mem = (Try-Adb @("shell", "dumpsys", "meminfo", $pkg)).Out
        $pssKb = 0
        if ($mem -match 'TOTAL PSS:\s+(\d+)') { $pssKb = [int]$Matches[1] }
        elseif ($mem -match 'TOTAL\s+(\d+)') { $pssKb = [int]$Matches[1] }
        $el = [math]::Round($sw.Elapsed.TotalSeconds, 1)
        $report.mixedSoak.samples += [ordered]@{ elapsedSec = $el; pid = $curPid; totalPssMiB = [math]::Round($pssKb / 1024.0, 2) }
        if (($el - $lastPrint) -ge 60) {
            $lastPrint = $el
            Write-Host ("  [Android 2C] t={0}s/{1}s pid={2} pss={3}MiB" -f $el, $MixedSoakSeconds, $curPid, [math]::Round($pssKb / 1024.0, 2))
        }
        Start-Sleep -Seconds 15
    }
} finally {
    $null = Try-Adb @("shell", "svc", "power", "stayon", "false")
}
if ($null -eq $mixRes -or -not $mixRes.passed) {
    throw "Android mixed soak failed or timed out: $($mixRes | ConvertTo-Json -Compress)"
}
$report.mixedSoak.passed = $true
$report.mixedSoak.details = $mixRes
Write-Host "  [Android 2C] Mixed soak PASS ($($mixRes | ConvertTo-Json -Compress))"
Force-Stop-Confirmed

# Re-install ordinary release APK as clean final state on phone.
$null = Invoke-Adb @("install", "-r", (Resolve-Path $ReleaseApk).Path)

$reportDir = Split-Path -Parent $ReportJsonPath
if ($reportDir) { New-Item -ItemType Directory -Path $reportDir -Force | Out-Null }
$report | ConvertTo-Json -Depth 8 | Set-Content -Path $ReportJsonPath -Encoding UTF8
Write-Host "=== ALL ANDROID PHASE 0 REAL-DEVICE SOAK SUITES PASSED! Report: $ReportJsonPath ==="
} finally {
    $null = Try-Adb @("shell", "svc", "power", "stayon", "false")
}
