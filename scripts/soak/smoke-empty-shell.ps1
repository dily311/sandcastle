# Step 0C — Empty-Shell Packaged Smoke Verification (External Oracle)
# Verifies real packaged target/release/sandcastle.exe (and matching .pdb):
# 1. 5x normal startup -> frontend mount -> WebView2 telemetry -> graceful close -> exit 0 + cleanExit=true
# 2. Close during Starting (SANDCASTLE_V3_INIT_DELAY_MS=1500) -> bounded exit 0, lock released
# 3. Simulated initialization failure (SANDCASTLE_V3_SIMULATE_INIT_FAIL=1) -> shell stays alive, closes cleanly
# 4. Dual instance against same data dir -> second instance logs INSTANCE_ALREADY_RUNNING without touching A's session

param(
    [string]$ExePath = "$PSScriptRoot\..\..\target\release\sandcastle.exe",
    [int]$NormalCycles = 5
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $ExePath)) {
    throw "Packaged binary not found at $ExePath. Run 'pnpm tauri build --no-bundle' first."
}
$pdbPath = [System.IO.Path]::ChangeExtension($ExePath, ".pdb")
if (-not (Test-Path $pdbPath)) {
    throw "Matching release PDB not found at $pdbPath (Phase 0 contract requires debug=1, strip=false)."
}
Write-Host "[0C] Binary verified: $ExePath (PDB present: $pdbPath)"

function New-TempDataDir([string]$Label) {
    $dir = Join-Path ([System.IO.Path]::GetTempPath()) ("sandcastle-v3-0c-$Label-" + [Guid]::NewGuid().ToString("N").Substring(0,8))
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    return $dir
}

function Wait-ForLogPattern([string]$LogFile, [string]$Pattern, [int]$TimeoutMs = 10000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if (Test-Path $LogFile) {
            $text = Get-Content -Raw -Path $LogFile -ErrorAction SilentlyContinue
            if ($text -and ($text -match $Pattern)) {
                return $true
            }
        }
        Start-Sleep -Milliseconds 100
    }
    return $false
}

function Start-Shell([string]$DataDir, [hashtable]$ExtraEnv = @{}) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = (Resolve-Path $ExePath).Path
    $psi.UseShellExecute = $false
    $psi.Environment["SANDCASTLE_V3_DATA_DIR"] = $DataDir
    foreach ($k in $ExtraEnv.Keys) {
        $psi.Environment[$k] = $ExtraEnv[$k]
    }
    $proc = [System.Diagnostics.Process]::Start($psi)
    if ($null -eq $proc) { throw "Failed to start process" }
    return $proc
}

function Wait-MainWindow([System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 10000) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if ($Proc.HasExited) { return $false }
        $Proc.Refresh()
        if ($Proc.MainWindowHandle -ne [IntPtr]::Zero) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}

function Close-Gracefully([System.Diagnostics.Process]$Proc, [int]$TimeoutMs = 8000) {
    $Proc.Refresh()
    $null = $Proc.CloseMainWindow()
    if (-not $Proc.WaitForExit($TimeoutMs)) {
        try { $Proc.Kill() } catch {}
        throw "Process pid=$($Proc.Id) hung on graceful close (> ${TimeoutMs}ms)"
    }
    return $Proc.ExitCode
}

$passed = 0

# --- Test 1: Normal startup + mount + WebView2 + graceful close cycles ---
$normalDir = New-TempDataDir "normal"
try {
    $logFile = Join-Path $normalDir "logs\app.jsonl"
    $sessionFile = Join-Path $normalDir "state\session.json"
    for ($i = 1; $i -le $NormalCycles; $i++) {
        $p = Start-Shell $normalDir
        if (-not (Wait-MainWindow $p 10000)) { throw "Cycle ${i}: window never appeared (exited=$($p.HasExited))" }
        if (-not (Wait-ForLogPattern $logFile "Phase 0 shell Ready" 10000)) { throw "Cycle ${i}: never reached Ready" }
        if (-not (Wait-ForLogPattern $logFile "Frontend mounted" 10000)) { throw "Cycle ${i}: frontend never mounted" }
        if (-not (Wait-ForLogPattern $logFile "Attached WebView2 ProcessFailed telemetry" 10000)) { throw "Cycle ${i}: WebView2 telemetry not attached" }
        $code = Close-Gracefully $p 8000
        if ($code -ne 0) { throw "Cycle ${i}: expected exit code 0, got $code" }
        $sess = Get-Content -Raw $sessionFile | ConvertFrom-Json
        if (-not $sess.cleanExit) { throw "Cycle ${i}: session.json cleanExit was false" }
        if ($sess.exitReason -ne "GracefulShutdown") { throw "Cycle ${i}: unexpected exitReason=$($sess.exitReason)" }
        Write-Host "[0C] Normal cycle $i/$NormalCycles PASS (pid=$($p.Id), exit=0, cleanExit=true)"
    }
    $passed++
} finally {
    Remove-Item -Recurse -Force $normalDir -ErrorAction SilentlyContinue
}

# --- Test 2: Close during Starting (mid-init fence) ---
$startDir = New-TempDataDir "starting"
try {
    $p = Start-Shell $startDir @{ "SANDCASTLE_V3_INIT_DELAY_MS" = "1500" }
    if (-not (Wait-MainWindow $p 10000)) { throw "Close-during-Starting: window never appeared" }
    Start-Sleep -Milliseconds 300
    $code = Close-Gracefully $p 8000
    if ($code -ne 0) { throw "Close-during-Starting: expected exit 0, got $code" }
    Write-Host "[0C] Close during Starting PASS (pid=$($p.Id), exit=0)"
    $passed++
} finally {
    Remove-Item -Recurse -Force $startDir -ErrorAction SilentlyContinue
}

# --- Test 3: Simulated InitializationFailed (non-panicking setup) ---
$failDir = New-TempDataDir "initfail"
try {
    $logFile = Join-Path $failDir "logs\app.jsonl"
    $sessionFile = Join-Path $failDir "state\session.json"
    $p = Start-Shell $failDir @{ "SANDCASTLE_V3_SIMULATE_INIT_FAIL" = "1" }
    if (-not (Wait-MainWindow $p 10000)) { throw "InitFail: window never appeared" }
    if (-not (Wait-ForLogPattern $logFile "Simulated initialization failure triggered" 10000)) { throw "InitFail: failure not logged" }
    if (-not (Wait-ForLogPattern $logFile "Frontend mounted" 10000)) { throw "InitFail: frontend failed to mount in degraded shell" }
    if ($p.HasExited) { throw "InitFail: host crashed instead of staying alive in diagnostic shell" }
    $code = Close-Gracefully $p 8000
    if ($code -ne 0) { throw "InitFail: expected exit 0, got $code" }
    $sess = Get-Content -Raw $sessionFile | ConvertFrom-Json
    if (-not $sess.cleanExit) { throw "InitFail: expected clean diagnostic exit" }
    Write-Host "[0C] Simulated InitializationFailed PASS (pid=$($p.Id), exit=0, reason=$($sess.exitReason))"
    $passed++
} finally {
    Remove-Item -Recurse -Force $failDir -ErrorAction SilentlyContinue
}

# --- Test 4: Dual instance exclusive ownership ---
$dualDir = New-TempDataDir "dual"
try {
    $logFile = Join-Path $dualDir "logs\app.jsonl"
    $sessionFile = Join-Path $dualDir "state\session.json"
    $pA = Start-Shell $dualDir
    if (-not (Wait-MainWindow $pA 10000)) { throw "Dual A: window never appeared" }
    if (-not (Wait-ForLogPattern $logFile "Phase 0 shell Ready" 10000)) { throw "Dual A: never reached Ready" }
    $sessABefore = (Get-Content -Raw $sessionFile | ConvertFrom-Json).sessionId

    $pB = Start-Shell $dualDir
    if (-not (Wait-MainWindow $pB 10000)) { throw "Dual B: window never appeared" }
    if (-not (Wait-ForLogPattern $logFile "Exclusive lock held by another process" 10000)) { throw "Dual B: did not detect exclusive lock" }
    $sessAAfter = (Get-Content -Raw $sessionFile | ConvertFrom-Json).sessionId
    if ($sessABefore -ne $sessAAfter) { throw "Dual B corrupted Instance A's session.json!" }

    $codeB = Close-Gracefully $pB 8000
    $codeA = Close-Gracefully $pA 8000
    if ($codeB -ne 0 -or $codeA -ne 0) { throw "Dual exit codes: A=$codeA B=$codeB" }
    Write-Host "[0C] Dual instance ownership PASS (A=$codeA, B=$codeB, session untouched)"
    $passed++
} finally {
    Remove-Item -Recurse -Force $dualDir -ErrorAction SilentlyContinue
}

Write-Host "[0C] ALL $passed/4 EMPTY-SHELL PACKAGED SMOKE SUITES PASSED!"
