package com.dilly311.sandcastle.v3

import android.Manifest
import android.app.Activity
import android.app.ActivityManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.system.Os
import android.util.Base64
import android.util.Log
import androidx.webkit.WebViewFeature
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.WindowCompat
import androidx.webkit.WebViewCompat
import com.dilly311.sandcastle.v3.notify.NotifyPoster
import java.io.File
import java.io.OutputStream
import java.lang.ref.WeakReference
import java.util.UUID
import org.json.JSONObject

private const val TAG = "SandcastleV3Diag"

class NotifyOpenBridge {
  @Volatile var pending: String? = null

  fun take(): String? {
    val p = pending
    pending = null
    return p
  }
}

/** The page draws behind the system bars, so their icons follow the app's theme, not the device's. */
class SystemBars(private val activity: MainActivity) {
  fun setDark(dark: Boolean) {
    activity.runOnUiThread {
      WindowCompat.getInsetsController(activity.window, activity.window.decorView).run {
        isAppearanceLightStatusBars = !dark
        isAppearanceLightNavigationBars = !dark
      }
    }
  }
}

/** Asks where to put a file and writes it there. A WebView cannot download by itself. */
class FileSaver(private val activity: MainActivity) {
  private var pending: ((OutputStream) -> Unit)? = null
  private val launcher = activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
    val write = pending
    pending = null
    val uri = result.data?.data
    if (result.resultCode != Activity.RESULT_OK || uri == null || write == null) return@registerForActivityResult
    Thread {
      runCatching { activity.contentResolver.openOutputStream(uri, "wt")!!.use(write) }
        .onFailure {
          Log.w(TAG, "Failed to save a file", it)
          activity.tellPage("sc-save-failed")
        }
    }.start()
  }

  fun save(name: String, mimeType: String, dataBase64: String) {
    val bytes = Base64.decode(dataBase64, Base64.DEFAULT)
    ask(name, mimeType) { it.write(bytes) }
  }

  /** For exports too large to pass through the page. Only what the app put in its cache. */
  fun saveFrom(path: String, name: String, mimeType: String) {
    val file = File(path).canonicalFile
    if (!file.startsWith(activity.cacheDir.canonicalFile) || !file.isFile) return activity.tellPage("sc-save-failed")
    ask(name, mimeType) { out -> file.inputStream().use { it.copyTo(out) } }
  }

  private fun ask(name: String, mimeType: String, write: (OutputStream) -> Unit) {
    activity.runOnUiThread {
      pending = write
      launcher.launch(
        Intent(Intent.ACTION_CREATE_DOCUMENT)
          .addCategory(Intent.CATEGORY_OPENABLE)
          .setType(mimeType)
          .putExtra(Intent.EXTRA_TITLE, name),
      )
    }
  }
}

class MainActivity : TauriActivity() {
  private lateinit var activityInstanceId: String
  private var diagDir: File? = null
  private val notifyOpen = NotifyOpenBridge()
  private val fileSaver = FileSaver(this)
  val musicPicker = MusicPicker(this)
  val epubPicker = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
    EpubBridge.picked(result.data?.data?.takeIf { result.resultCode == Activity.RESULT_OK })
  }
  val youtube = AndroidYoutubeHost(this)
  private var webView: WebView? = null
  private var pendingPermissionCallback: ((Boolean) -> Unit)? = null
  private val notifyPermissionLauncher =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
      val cb = pendingPermissionCallback
      pendingPermissionCallback = null
      cb?.invoke(granted)
    }

  private var pendingLocalNetwork: ((Boolean) -> Unit)? = null
  private val localNetworkLauncher =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
      val cb = pendingLocalNetwork
      pendingLocalNetwork = null
      cb?.invoke(granted)
    }

  fun requestLocalNetwork(callback: (Boolean) -> Unit) {
    runOnUiThread {
      pendingLocalNetwork?.invoke(false)
      pendingLocalNetwork = callback
      localNetworkLauncher.launch(LocalNetwork.PERMISSION)
    }
  }

  fun tellPage(event: String) = runOnUiThread { webView?.evaluateJavascript("window.dispatchEvent(new Event('$event'))", null) }

  fun requestNotifyPermission(callback: (Boolean) -> Unit) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || NotifyPoster.hasPermission(applicationContext)) {
      callback(true)
      return
    }
    runOnUiThread {
      pendingPermissionCallback?.invoke(false)
      pendingPermissionCallback = callback
      notifyPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
  }

  // The WebView skips history entries made by a swipe, so the page decides what back means.
  override val handleBackNavigation = false
  private val back = object : OnBackPressedCallback(true) {
    override fun handleOnBackPressed() {
      val view = webView
      if (view == null) {
        moveTaskToBack(true)
        return
      }
      view.evaluateJavascript("window.sandcastleBack ? window.sandcastleBack() : false") { handled ->
        if (handled != "true") moveTaskToBack(true)
      }
    }
  }

  // Tauri's own plugin also listens for back, and the listener added last is asked first.
  override fun onWebViewHistoryChanged(webView: WebView) {
    super.onWebViewHistoryChanged(webView)
    runOnUiThread {
      back.remove()
      onBackPressedDispatcher.addCallback(this, back)
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
    if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
    val allowedOrigins = mutableSetOf("http://tauri.localhost", "https://tauri.localhost")
    if (BuildConfig.DEBUG) allowedOrigins.addAll(setOf("http://localhost:1420", "http://127.0.0.1:1420"))
    val bars = SystemBars(this)
    WebViewCompat.addWebMessageListener(webView, "SandcastleMainBridge", allowedOrigins) { _, message, _, isMainFrame, reply ->
      if (!isMainFrame) return@addWebMessageListener
      runCatching {
        val request = JSONObject(message.data ?: return@addWebMessageListener)
        when (request.getString("kind")) {
          "notify.take" -> {
            val id = request.getString("id")
            reply.postMessage(JSONObject().put("id", id).put("payload", notifyOpen.take() ?: JSONObject.NULL).toString())
          }
          "bars.dark" -> bars.setDark(request.getBoolean("dark"))
          "files.save" -> fileSaver.save(request.getString("name"), request.getString("mimeType"), request.getString("dataBase64"))
          "files.saveFrom" -> fileSaver.saveFrom(request.getString("path"), request.getString("name"), request.getString("mimeType"))
          else -> Unit
        }
      }.onFailure { tellPage("sc-save-failed") }
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    activityInstanceId = UUID.randomUUID().toString()
    configureEnvironment()
    SecretBox.ensure()
    LocalNetwork.ensureLoaded()
    MusicBridge.attach(this)
    EpubBridge.attach(this)
    LocalNetwork.activity = WeakReference(this)
    lifecycleEvent("onCreate")
    recordExitHistory()
    recordWebViewPackage()
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    onBackPressedDispatcher.addCallback(this, back)
    if (savedInstanceState == null) takeNotifyOpen(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    if (takeNotifyOpen(intent)) {
      webView?.evaluateJavascript("window.dispatchEvent(new Event('sc-notify-open'))", null)
    }
  }

  private fun takeNotifyOpen(intent: Intent?): Boolean {
    val open = intent?.getStringExtra(NotifyPoster.EXTRA_OPEN) ?: return false
    intent.removeExtra(NotifyPoster.EXTRA_OPEN)
    notifyOpen.pending = open
    return true
  }

  private fun configureEnvironment() {
    // The launcher is exported. Only accept a single directory name below runs/.
    val subdir = intent.getStringExtra("data_subdir")?.takeIf {
      it.isNotBlank() && it != "." && it != ".." && '/' !in it && '\\' !in it && '\u0000' !in it
    }
    val runPath = subdir?.let { "runs/$it" }
    val external = runCatching { getExternalFilesDir(null) }
      .onFailure { Log.w(TAG, "External diagnostics unavailable", it) }.getOrNull()
    diagDir = external?.let { File(it, runPath ?: "default") }

    // SQLite WAL and instance.lock require internal storage, including on default launches.
    setEnv("DATA_DIR", (runPath?.let { File(filesDir, it) } ?: filesDir).absolutePath)
    setEnv("ANDROID_DIAG_DIR", diagDir?.absolutePath)
    setEnv("SOAK_SCENARIO", intent.getStringExtra("soak_scenario"))
    setEnv("SOAK_SECONDS", numericExtra("soak_seconds"))
    setEnv("INIT_DELAY_MS", numericExtra("init_delay_ms"))
    setEnv("SIMULATE_INIT_FAIL", intent.getStringExtra("simulate_init_fail"))
  }

  @Suppress("DEPRECATION")
  private fun numericExtra(name: String): String? = when (val value = intent.extras?.get(name)) {
    is String, is Int -> value.toString()
    else -> null
  }

  private fun setEnv(suffix: String, value: String?) {
    val key = "SANDCASTLE_V3_$suffix"
    runCatching {
      if (value == null || '\u0000' in value) Os.unsetenv(key) else Os.setenv(key, value, true)
    }.onFailure { Log.w(TAG, "Failed to update $key", it) }
  }

  private fun recordExitHistory() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
    runCatching {
      val manager = getSystemService(ActivityManager::class.java) ?: return
      for (exit in manager.getHistoricalProcessExitReasons(packageName, 0, 5)) {
        record("android_exit_info.jsonl", JSONObject()
          .put("pid", exit.pid)
          .put("reason", exit.reason)
          .put("status", exit.status)
          .put("importance", exit.importance)
          .put("timestamp", exit.timestamp)
          .put("description", exit.description ?: JSONObject.NULL))
      }
    }.onFailure { Log.w(TAG, "Process exit history unavailable", it) }
  }

  private fun recordWebViewPackage() {
    val provider = runCatching { WebViewCompat.getCurrentWebViewPackage(this) }
      .onFailure { Log.w(TAG, "WebView provider unavailable", it) }.getOrNull()
    setEnv("ANDROID_WEBVIEW_VERSION", provider?.versionName)
    lifecycleEvent("webview", JSONObject()
      .put("packageName", provider?.packageName ?: JSONObject.NULL)
      .put("versionName", provider?.versionName ?: JSONObject.NULL))
  }

  private fun lifecycleEvent(event: String, fields: JSONObject = JSONObject()) {
    record("android_lifecycle.jsonl", fields
      .put("event", event)
      .put("timestamp", System.currentTimeMillis())
      .put("pid", Process.myPid())
      .put("activityInstanceId", activityInstanceId)
      .put("isChangingConfigurations", isChangingConfigurations)
      .put("isFinishing", isFinishing))
  }

  private fun record(fileName: String, fields: JSONObject) {
    val line = fields.toString()
    Log.i(TAG, line)
    val logs = File(diagDir ?: return, "logs")
    runCatching {
      logs.mkdirs()
      File(logs, fileName).appendText("$line\n")
    }.onFailure { Log.w(TAG, "Failed to append $fileName", it) }
  }

  override fun onResume() {
    super.onResume()
    youtube.resume()
    lifecycleEvent("onResume")
  }

  override fun onPause() {
    youtube.pause()
    lifecycleEvent("onPause")
    super.onPause()
  }

  override fun onStop() {
    lifecycleEvent("onStop")
    super.onStop()
  }

  override fun onDestroy() {
    youtube.destroy()
    musicPicker.finish(emptyList())
    MusicBridge.detach(this)
    EpubBridge.detach(this)
    lifecycleEvent("onDestroy")
    super.onDestroy()
  }
}
