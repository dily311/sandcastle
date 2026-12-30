package com.dilly311.sandcastle.v3

import android.view.Gravity
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import kotlin.math.roundToInt
import org.json.JSONObject

/** This view never participates in Wry, the app's message listener or Tauri IPC. */
class AndroidYoutubeHost(private val activity: MainActivity) {
  private var view: WebView? = null
  private var active: Long? = null
  private var token = ""
  private var last: JSONObject? = null
  private val origin = "https://${BuildConfig.APPLICATION_ID}"
  private external fun report(json: String)

  private fun bounds(b: JSONObject): FrameLayout.LayoutParams {
    fun dp(n: Int) = (activity.resources.displayMetrics.density * n).roundToInt()
    return FrameLayout.LayoutParams(dp(b.getInt("width").coerceAtLeast(200)), dp(b.getInt("height").coerceAtLeast(200))).apply {
      // The visual viewport uses physical left/top, including negative offsets in RTL.
      gravity = Gravity.TOP or Gravity.LEFT
      leftMargin = dp(b.getInt("x"))
      topMargin = dp(b.getInt("y"))
    }
  }

  fun command(args: JSONObject) {
    when (args.getString("cmd")) {
      "close" -> if (args.isNull("input") || active == args.getLong("input")) destroy()
      "open" -> open(args)
      "control" -> {
        val input = args.getJSONObject("input")
        val gen = input.getLong("playGen")
        val action = input.getJSONObject("action")
        val kind = action.getString("kind")
        if (kind == "bounds") {
          // A successful bounds response must mean we positioned this exact player.
          check(active == gen)
          checkNotNull(view).layoutParams = bounds(action.getJSONObject("value"))
        } else if (active == gen) {
          control(kind, action.opt("value"))
        }
      }
    }
  }

  private fun control(kind: String, value: Any? = null) {
    val data = JSONObject().put("cmd", kind).put("token", token).put("playGen", active).put("value", value)
    view?.evaluateJavascript("window.control && window.control($data)", null)
  }

  @Suppress("SetJavaScriptEnabled")
  private fun open(args: JSONObject) {
    check(WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER))
    val input = args.getJSONObject("input")
    val gen = input.getLong("playGen")
    if (active?.let { it >= gen } == true) return
    check(activity.lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.RESUMED))
    destroy()
    active = gen
    token = args.getString("token")
    val player = WebView(activity)
    view = player
    player.settings.apply {
      javaScriptEnabled = true
      domStorageEnabled = true
      allowFileAccess = false
      allowContentAccess = false
      mediaPlaybackRequiresUserGesture = false
    }
    player.webViewClient = object : WebViewClient() {
      override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean = request.isForMainFrame
    }
    WebViewCompat.addWebMessageListener(player, "MusicState", setOf(origin)) { _, message, _, isMainFrame, _ ->
      if (!isMainFrame || view !== player) return@addWebMessageListener
      runCatching {
        val data = JSONObject(message.data ?: return@addWebMessageListener)
        if (data.getString("token") != token || data.getLong("playGen") != active) return@addWebMessageListener
        data.remove("token")
        last = data
        report(data.toString())
      }
    }
    val layout = bounds(input.getJSONObject("bounds"))
    activity.findViewById<FrameLayout>(android.R.id.content).addView(player, layout)
    input.remove("bounds")
    input.put("cmd", "open").put("token", token).put("startSeconds", input.optInt("startSeconds", 0))
    val html = """<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
      <style>html,body,#player{margin:0;width:100%;height:100%;overflow:hidden}</style><div id="player"></div>
      <script>const expectedParentOrigin=null,initial=$input;
      ${args.getString("script")}</script>"""
    player.loadDataWithBaseURL("https://${BuildConfig.APPLICATION_ID}/", html, "text/html", "UTF-8", null)
  }

  fun pause() {
    control("pause")
    last?.let { report(it.put("state", 2).toString()) }
    view?.onPause()
  }

  fun resume() { view?.onResume() }

  fun destroy() {
    val old = view
    view = null
    token = ""
    active = null
    last = null
    if (old != null) {
      (old.parent as? FrameLayout)?.removeView(old)
      old.stopLoading()
      old.destroy()
    }
  }
}
