package com.dilly311.sandcastle.v3.notify

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.dilly311.sandcastle.v3.MainActivity

@InvokeArg
class ShowArgs {
  var id: Int = 0
  var title: String = ""
  var body: String = ""
  var icon: String? = null
  var circle: Boolean = false
  var silent: Boolean = false
  var disguised: Boolean = false
  var storyId: String? = null
  var channel: String? = null
  var at: Long? = null

  fun toSpec() = NotifySpec(id, title, body, icon, circle, silent, disguised, storyId, channel)
}

@InvokeArg
class CancelArgs {
  var id: Int = 0
}

@InvokeArg
class WatchArgs {
  var on: Boolean = false
}

@TauriPlugin
class NotifyPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun show(invoke: Invoke) {
    val args = invoke.parseArgs(ShowArgs::class.java)
    NotifyPoster.post(activity.applicationContext, args.toSpec())
    invoke.resolve()
  }

  @Command
  fun schedule(invoke: Invoke) {
    val args = invoke.parseArgs(ShowArgs::class.java)
    val at = args.at
    if (at == null) {
      NotifyPoster.post(activity.applicationContext, args.toSpec())
    } else {
      NotifyPoster.schedule(activity.applicationContext, args.toSpec(), at)
    }
    invoke.resolve()
  }

  @Command
  fun cancel(invoke: Invoke) {
    val args = invoke.parseArgs(CancelArgs::class.java)
    NotifyPoster.cancel(activity.applicationContext, args.id)
    invoke.resolve()
  }

  @Command
  fun watch(invoke: Invoke) {
    Away.watch(activity.applicationContext, invoke.parseArgs(WatchArgs::class.java).on)
    invoke.resolve()
  }

  @Command
  fun requestPermission(invoke: Invoke) {
    if (NotifyPoster.hasPermission(activity.applicationContext)) {
      invoke.resolve(JSObject().put("granted", true))
      return
    }
    val main = activity as? MainActivity
    if (main == null) {
      invoke.resolve(JSObject().put("granted", false))
      return
    }
    main.requestNotifyPermission { granted ->
      invoke.resolve(JSObject().put("granted", granted))
    }
  }
}
