# Full 30-Minute (1,800s) Windows Packaged Mixed Workload Soak Qualification
#
# Monitors real host PID, RSS MiB, PrivateMemory MiB, Handle count every 15s,
# checks post-warmup (5m -> 30m) drift against plans/archive/v3-task-contract.md thresholds,
# verifies 0 WebView2 ProcessFailed records, cleanExit=true, exitCode=0, and invariants.

param(
    [string]$SoakExe = "$PSScriptRoot\..\..\target\phase0-soak\sandcastle.exe",
    [int]$DurationSeconds = 1800,
    [int]$SampleIntervalSeconds = 15,
    [string]$ReportJsonPath = "$PSScriptRoot\..\..\target\phase0-windows-30m-report.json"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $SoakExe)) { throw "Soak binary not found: $SoakExe" }
$pdb = [System.IO.Path]::ChangeExtension($SoakExe, ".pdb")
if (-not (Test-Path $pdb)) { throw "Matching PDB missing: $pdb" }

$dataDir = Join-Path ([System.IO.Path]::GetTempPath()) ("sandcastle-v3-soak30m-" + [Guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory -Path $dataDir -Force | Out-Null

$commit = (git rev-parse HEAD).Trim()
$dirtyText = ((git status --porcelain -- ':!.claude/launch.json') -join "`n").Trim()
$dirty = [bool]$dirtyText
$osVersion = [System.Environment]::OSVersion.VersionString

$samples = @()
$proc = $null

try {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = (Resolve-Path $SoakExe).Path
    $psi.UseShellExecute = $false
    $psi.Environment["SANDCASTLE_V3_DATA_DIR"] = $dataDir
    $psi.Environment["SANDCASTLE_V3_SOAK_SCENARIO"] = "mixed_soak"
    $psi.Environment["SANDCASTLE_V3_SOAK_SECONDS"] = "$DurationSeconds"
    $proc = [System.Diagnostics.Process]::Start($psi)

    Write-Host "[30m-SOAK] Started pid=$($proc.Id) duration=${DurationSeconds}s dataDir=$dataDir"
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $maxWaitSec = $DurationSeconds + 180
    $lastPrintSec = -120

    while (-not $proc.HasExited) {
        $elapsed = [math]::Round($sw.Elapsed.TotalSeconds, 1)
        if ($elapsed -gt $maxWaitSec) {
            try { $proc.Kill() } catch {}
            throw "30m soak exceeded max wait (${maxWaitSec}s)"
        }
        try {
            $pi = Get-Process -Id $proc.Id -ErrorAction Stop
            $s = [ordered]@{
                elapsedSec = $elapsed
                rssMiB = [math]::Round($pi.WorkingSet64 / 1MB, 2)
                privateMiB = [math]::Round($pi.PrivateMemorySize64 / 1MB, 2)
                handles = $pi.HandleCount
            }
            $samples += $s
            if (($elapsed - $lastPrintSec) -ge 120) {
                $lastPrintSec = $elapsed
                Write-Host ("  [30m-SOAK] t={0}s/{1}s rss={2}MiB private={3}MiB handles={4}" -f $elapsed, $DurationSeconds, $s.rssMiB, $s.privateMiB, $s.handles)
            }
        } catch {}
        Start-Sleep -Seconds $SampleIntervalSeconds
    }

    $exitCode = $proc.ExitCode
    $resFile = Join-Path $dataDir "logs\soak_result.json"
    $wvLog = Join-Path $dataDir "logs\webview.jsonl"
    $sessionFile = Join-Path $dataDir "state\session.json"
    $dbFile = Join-Path $dataDir "tasks.db"

    if ($exitCode -ne 0) { throw "30m soak exited with non-zero code: $exitCode" }
    if (-not (Test-Path $resFile)) { throw "30m soak missing soak_result.json" }
    $soakRes = Get-Content -Raw $resFile | ConvertFrom-Json
    if (-not $soakRes.passed) { throw "30m soak failed inside driver: $($soakRes | ConvertTo-Json -Compress)" }

    $sess = Get-Content -Raw $sessionFile | ConvertFrom-Json
    if (-not $sess.cleanExit) { throw "30m soak ended with cleanExit=false (reason=$($sess.exitReason))" }

    $wvFailures = 0
    if (Test-Path $wvLog) {
        $wvFailures = (Get-Content $wvLog | Where-Object { $_.Trim() }).Count
    }
    if ($wvFailures -gt 0) { throw "WebView2 ProcessFailed occurred during 30m soak: $wvFailures" }

    $dbSizeMiB = if (Test-Path $dbFile) { [math]::Round((Get-Item $dbFile).Length / 1MB, 2) } else { 0 }

    # Post-warmup drift analysis (baseline = first sample >= 300s, final = last sample)
    $warmupSample = $samples | Where-Object { $_.elapsedSec -ge 300 } | Select-Object -First 1
    if ($null -eq $warmupSample) { $warmupSample = $samples | Select-Object -First 1 }
    $finalSample = $samples | Select-Object -Last 1

    $rssDeltaMiB = [math]::Round(($finalSample.rssMiB - $warmupSample.rssMiB), 2)
    $rssGrowthPct = if ($warmupSample.rssMiB -gt 0) { [math]::Round(($rssDeltaMiB / $warmupSample.rssMiB) * 100, 2) } else { 0 }
    $handleDelta = $finalSample.handles - $warmupSample.handles
    $handleGrowthPct = if ($warmupSample.handles -gt 0) { [math]::Round(($handleDelta / $warmupSample.handles) * 100, 2) } else { 0 }

    $rssThresholdPass = ($rssGrowthPct -le 25.0) -or ($rssDeltaMiB -le 50.0)
    $handleThresholdPass = ($handleGrowthPct -le 10.0)

    $report = [ordered]@{
        timestampUtc = (Get-Date).ToUniversalTime().ToString("o")
        commit = $commit
        dirtyTree = $dirty
        os = $osVersion
        soakExe = (Resolve-Path $SoakExe).Path
        pid = $proc.Id
        durationSeconds = $DurationSeconds
        totalElapsedSeconds = [math]::Round($sw.Elapsed.TotalSeconds, 1)
        exitCode = $exitCode
        cleanExit = $sess.cleanExit
        exitReason = $sess.exitReason
        webviewFailures = $wvFailures
        dbSizeMiB = $dbSizeMiB
        driverResult = $soakRes
        postWarmupDrift = [ordered]@{
            warmupAtSec = $warmupSample.elapsedSec
            finalAtSec = $finalSample.elapsedSec
            warmupRssMiB = $warmupSample.rssMiB
            finalRssMiB = $finalSample.rssMiB
            rssDeltaMiB = $rssDeltaMiB
            rssGrowthPct = $rssGrowthPct
            rssThresholdPass = $rssThresholdPass
            warmupHandles = $warmupSample.handles
            finalHandles = $finalSample.handles
            handleDelta = $handleDelta
            handleGrowthPct = $handleGrowthPct
            handleThresholdPass = $handleThresholdPass
        }
        passed = ($soakRes.passed -and $sess.cleanExit -and ($wvFailures -eq 0) -and $rssThresholdPass -and $handleThresholdPass)
        sampleCount = $samples.Count
        samples = $samples
    }

    $reportDir = Split-Path -Parent $ReportJsonPath
    if ($reportDir) { New-Item -ItemType Directory -Path $reportDir -Force | Out-Null }
    $report | ConvertTo-Json -Depth 8 | Set-Content -Path $ReportJsonPath -Encoding UTF8

    Write-Host ("[30m-SOAK] Finished! exit=0 cleanExit={0} completed={1} failed={2} cancelled={3} db={4}MiB" -f $sess.cleanExit, $soakRes.completed, $soakRes.failed, $soakRes.cancelled, $dbSizeMiB)
    Write-Host ("[30m-SOAK] Post-warmup drift: RSS {0} -> {1} MiB ({2} MiB / {3}%, pass={4}) | Handles {5} -> {6} ({7}%, pass={8})" -f $warmupSample.rssMiB, $finalSample.rssMiB, $rssDeltaMiB, $rssGrowthPct, $rssThresholdPass, $warmupSample.handles, $finalSample.handles, $handleGrowthPct, $handleThresholdPass)
    Write-Host "[30m-SOAK] Report saved: $ReportJsonPath"

    if (-not $report.passed) {
        throw "30m soak failed drift or invariant threshold!"
    }
} finally {
    if ($proc -and -not $proc.HasExited) { try { $proc.Kill() } catch {} }
    Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue
}
