---
name: sandcastle-android-verify
description: >-
  Build, install, launch, and run live WebView CDP end-to-end verification and
  screenshot inspection for Sandcastle v3 on a real Android arm64 device. Use
  when the user asks to verify on a real Android phone, build/install an Android
  APK, or diagnose Android-only runtime issues.
---

# Sandcastle v3 Android Real-Device Verification

Use this runbook to verify `Sandcastle v3` end-to-end on a connected Android arm64 device without clobbering the user's release install or leaving test data behind.

## 1. Pre-flight Device & Toolchain Check

```powershell
adb wait-for-device
adb devices -l
Write-Host "ANDROID_HOME=$env:ANDROID_HOME NDK_HOME=$env:NDK_HOME JAVA_HOME=$env:JAVA_HOME"
```

Confirm a connected `device` serial (not `unauthorized` or `offline`).

## 2. Build & Install Debug APK (`.dev` Suffix)

`src-tauri/tauri.conf.json` sets `bundle.android.debugApplicationIdSuffix = ".dev"`, so debug builds install as `com.dilly311.sandcastle.v3.dev` alongside any release `com.dilly311.sandcastle.v3` package and exercise real in-place SQLite migration on existing `.dev` data.

```powershell
pnpm tauri android build --apk --target aarch64 --debug
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

Verify in build output that `libsandcastle_lib.so` links only standard Android bionic libraries (`libandroid.so`, `libdl.so`, `liblog.so`, `libm.so`, `libc.so`).

Install and cold-launch:

```powershell
$apk = "src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk"
adb -s <SERIAL> install -r $apk
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
adb -s <SERIAL> logcat -c
adb -s <SERIAL> shell am force-stop com.dilly311.sandcastle.v3.dev
adb -s <SERIAL> shell am start -W -n com.dilly311.sandcastle.v3.dev/com.dilly311.sandcastle.v3.MainActivity
```

## 3. Process Health, Logcat Panic Scan & Screenshot

Always inspect `--pid` logcat for `panicked` and `RustStdoutStderr`, even when the app stays alive — isolated worker threads (such as `story-js`) catch panics without crashing the process.

```powershell
$appPid = (adb -s <SERIAL> shell pidof com.dilly311.sandcastle.v3.dev).Trim()
Write-Host "APP_PID=$appPid"
adb -s <SERIAL> logcat -d --pid=$appPid -v time | Select-String -Pattern "panicked|FATAL|AndroidRuntime|RustStdoutStderr" | Select-Object -Last 40
cmd /c "adb -s <SERIAL> exec-out screencap -p > <SCRATCH_DIR>\android-screen.png"
```

Inspect `<SCRATCH_DIR>\android-screen.png` with `read_file` to verify real UI rendering, contrast, and text wrapping.

## 4. Live WebView CDP E2E Verification

1. Confirm the DevTools socket exists:
   ```powershell
   adb -s <SERIAL> shell "grep -a webview_devtools_remote /proc/net/unix"
   ```
2. Run `adb forward` and your Node.js CDP script in the **same command** (an `adb` daemon restart drops previous port forwards):
   ```powershell
   adb wait-for-device
   $appPid = (adb -s <SERIAL> shell pidof com.dilly311.sandcastle.v3.dev).Trim()
   adb -s <SERIAL> forward tcp:9222 "localabstract:webview_devtools_remote_$appPid"
   node "<SCRATCH_DIR>\android-smoke.mjs"
   ```
3. Inside CDP `Runtime.evaluate`, call real Rust commands via `window.__TAURI_INTERNALS__.invoke`:
   - `health_v1`: check `lifecycleState.phase === "ready"`, `pragmasVerified === true`, `webviewProcessFailures === 0`, `leakedWorkers === 0`.
   - `story_list_v1({ includeDeleted: false })`: obtain live `visibilityEpoch` and `restoreGeneration` from returned story records before calling `VisibilityFence`-protected commands (e.g., `user_script_run_manual_v1`).
   - Exercise both STscript and Boa JavaScript (`user_script_test_run_v1`, TOCTOU mismatch on `user_script_set_approval_v1`, and `user_script_run_manual_v1`) to catch Android arm64 TBI/MTE runtime issues.
   - To inspect a newly IPC-created story in Svelte UI, set `location.hash = "#/story/" + storyId` and reload so the store refreshes its story list.

## 5. Mandatory Cleanup

Leave zero temporary test stories or dangling port forwards on the device:

1. Filter temporary stories with `!s.deleted` before calling `story_soft_delete_v1` (calling soft-delete on already-deleted IDs returns `STORY_NOT_FOUND`).
2. Permanently purge temporary test stories via `trash_purge_v1` and return the UI to `#/`.
3. Remove the forwarded port:
   ```powershell
   adb -s <SERIAL> forward --remove tcp:9222
   ```
