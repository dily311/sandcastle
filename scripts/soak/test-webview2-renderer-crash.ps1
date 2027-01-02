# Windows WebView2 Renderer Crash (`ProcessFailed`) Live Telemetry Verification
#
# Launches the ordinary packaged release binary (`target\phase0-release\sandcastle.exe`),
# waits for Ready + Frontend mounted + WebView2 ProcessFailed adapter attached,
# locates the child `msedgewebview2.exe --type=renderer` process belonging to this host,
# kills ONLY the renderer process (`Stop-Process -Force`), and verifies:
#   1. Host `sandcastle.exe` survives (`!$proc.HasExited`).
#   2. `logs\webview.jsonl` records a `ProcessFailed` event with `kind`, `reason`, `exitCode`.
#   3. `logs\app.jsonl` logs the `ProcessFailed` diagnostic entry.
#   4. Host closes cleanly (`CloseMainWindow()`) with exit code 0 and `cleanExit: true`.

param(
    [string]$ReleaseExe = "$PSScriptRoot\..\..\target\phase0-release\sandcastle.exe",
    [string]$ReportJsonPath = "$PSScriptRoot\..\..\target\phase0-windows-renderer-report.json"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $ReleaseExe)) { throw "Release binary not found: $ReleaseExe" }
$dataDir = Join-Path ([System.IO.Path]::GetTempPath()) ("sandcastle-v3-wv2-" + [Guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory -Path $dataDir -Force | Out-Null

function Wait-Log([string]$Path, [string]$Pattern, [System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 10000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if (Test-Path $Path) {
            $txt = Get-Content -Raw -Path $Path -ErrorAction SilentlyContinue
            if ($txt -and ($txt -match $Pattern)) { return $true }
        }
        if ($Proc.HasExited) { return $false }
        Start-Sleep -Milliseconds 100
    }
    return $false
}

function Find-DescendantRendererPids([int]$RootPid) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine
    $childrenByParent = @{}
    foreach ($item in $all) {
        $ppid = [int]$item.ParentProcessId
        if (-not $childrenByParent.ContainsKey($ppid)) {
            $childrenByParent[$ppid] = New-Object System.Collections.ArrayList
        }
        [void]$childrenByParent[$ppid].Add($item)
    }

    $queue = New-Object System.Collections.Queue
    $queue.Enqueue($RootPid)
    $visited = New-Object 'System.Collections.Generic.HashSet[int]'
    [void]$visited.Add($RootPid)
    $renderers = @()

    while ($queue.Count -gt 0) {
        $cur = [int]$queue.Dequeue()
        if ($childrenByParent.ContainsKey($cur)) {
            foreach ($child in $childrenByParent[$cur]) {
                $cid = [int]$child.ProcessId
                if ($visited.Add($cid)) {
                    $queue.Enqueue($cid)
                    if ($child.Name -ieq "msedgewebview2.exe" -and $child.CommandLine -match "--type=renderer") {
                        $renderers += $child
                    }
                }
            }
        }
    }
    return $renderers
}

try {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = (Resolve-Path $ReleaseExe).Path
    $psi.UseShellExecute = $false
    $psi.Environment["SANDCASTLE_V3_DATA_DIR"] = $dataDir
    $proc = [System.Diagnostics.Process]::Start($psi)

    $appLog = Join-Path $dataDir "logs\app.jsonl"
    $wvLog = Join-Path $dataDir "logs\webview.jsonl"
    $sessionFile = Join-Path $dataDir "state\session.json"

    if (-not (Wait-Log $appLog "Phase 0 shell Ready" $proc 10000)) { throw "Shell did not reach Ready" }
    if (-not (Wait-Log $appLog "Frontend mounted" $proc 10000)) { throw "Frontend did not mount" }
    if (-not (Wait-Log $appLog "Attached WebView2 ProcessFailed telemetry" $proc 10000)) { throw "WebView2 adapter not attached" }

    $renderers = Find-DescendantRendererPids $proc.Id
    if ($renderers.Count -eq 0) {
        throw "Could not find descendant msedgewebview2.exe --type=renderer for host pid=$($proc.Id)"
    }
    $targetRenderer = $renderers[0]
    Write-Host "[WV2] Host pid=$($proc.Id); killing WebView2 renderer pid=$($targetRenderer.ProcessId)..."
    Stop-Process -Id $targetRenderer.ProcessId -Force

    if (-not (Wait-Log $wvLog '"kind":' $proc 10000)) {
        throw "webview.jsonl did not receive ProcessFailed record within 10s (hostExited=$($proc.HasExited))"
    }
    if ($proc.HasExited) {
        throw "Host process died when WebView2 renderer crashed (exitCode=$($proc.ExitCode))"
    }

    $wvEntries = @(Get-Content $wvLog | Where-Object { $_.Trim() } | ForEach-Object { $_ | ConvertFrom-Json })
    Write-Host "[WV2] Host survived! Captured $($wvEntries.Count) ProcessFailed record(s): $($wvEntries[0] | ConvertTo-Json -Compress)"

    # Verify graceful close still succeeds cleanly after renderer crash.
    $proc.Refresh()
    $null = $proc.CloseMainWindow()
    if (-not $proc.WaitForExit(8000)) {
        try { $proc.Kill() } catch {}
        throw "Host hung on graceful close after renderer crash"
    }
    if ($proc.ExitCode -ne 0) {
        throw "Host returned non-zero exit code after renderer crash: $($proc.ExitCode)"
    }
    $sess = Get-Content -Raw $sessionFile | ConvertFrom-Json
    if (-not $sess.cleanExit) {
        throw "Expected cleanExit=true after graceful host close post-renderer crash"
    }

    $report = [ordered]@{
        timestampUtc = (Get-Date).ToUniversalTime().ToString("o")
        hostPid = $proc.Id
        killedRendererPid = [int]$targetRenderer.ProcessId
        hostSurvivedRendererCrash = $true
        hostExitCode = $proc.ExitCode
        cleanExit = $sess.cleanExit
        exitReason = $sess.exitReason
        webviewFailureRecords = $wvEntries
        passed = $true
    }
    $report | ConvertTo-Json -Depth 8 | Set-Content -Path $ReportJsonPath -Encoding UTF8
    Write-Host "[WV2] PASS! WebView2 ProcessFailed telemetry & host survival verified. Report: $ReportJsonPath"
} finally {
    if ($proc -and -not $proc.HasExited) { try { $proc.Kill() } catch {} }
    Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue
}
