package com.dilly311.sandcastle.notify

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

@InvokeArg
class ShowArgs {
  var id: Int = 0
  var title: String = ""
  var body: String = ""
  var icon: String? = null
  var circle: Boolean = false
  var silent: Boolean = false
  var convId: String? = null
  var game: Boolean = false
  var at: Long? = null

  fun toSpec() = NotifySpec(id, title, body, icon, circle, silent, convId, game)
}

@InvokeArg
class CancelArgs {
  var id: Int = 0
}

/**
 * 앱 알림 (M73). 기본 알림 플러그인은 그림을 앱 리소스 이름으로만 받아 캐릭터 그림 파일을 붙일 수 없어서 따로 둔다.
 * Rust `service::notify::android`가 부른다: show(바로) · schedule(그 시각에, 미리 쓴 선톡) · cancel
 */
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
}
