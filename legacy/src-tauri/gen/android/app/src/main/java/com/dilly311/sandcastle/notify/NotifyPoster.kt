package com.dilly311.sandcastle.notify

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Shader
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.dilly311.sandcastle.MainActivity
import com.dilly311.sandcastle.R
import org.json.JSONObject
import java.io.File

/** 알림 하나 (M73). 누르면 convId의 대화 또는 게임으로 */
data class NotifySpec(
  val id: Int,
  val title: String,
  val body: String,
  val icon: String?,
  val circle: Boolean,
  val silent: Boolean,
  val convId: String?,
  val game: Boolean,
) {
  fun toJson(): String = JSONObject()
    .put("id", id).put("title", title).put("body", body)
    .put("icon", icon ?: JSONObject.NULL).put("circle", circle).put("silent", silent)
    .put("convId", convId ?: JSONObject.NULL).put("game", game)
    .toString()

  /** 누르면 갈 곳 (MainActivity가 화면에 넘김). 없으면 null */
  fun openJson(): String? =
    if (convId == null && !game) null
    else JSONObject().put("convId", convId ?: JSONObject.NULL).put("game", game).toString()

  companion object {
    fun fromJson(raw: String?): NotifySpec? {
      if (raw == null) return null
      return try {
        val o = JSONObject(raw)
        NotifySpec(
        o.getInt("id"),
        o.optString("title"),
        o.optString("body"),
        if (o.isNull("icon")) null else o.optString("icon"),
        o.optBoolean("circle"),
        o.optBoolean("silent"),
        if (o.isNull("convId")) null else o.optString("convId"),
        o.optBoolean("game"),
        )
      } catch (_: Exception) {
        null
      }
    }
  }
}

object NotifyPoster {
  private const val CHANNEL_ID = "sandcastle-messages"
  const val EXTRA_OPEN = "sc_notify_open"
  private const val EXTRA_SPEC = "sc_notify_spec"
  private const val PREFS = "sc-notify-scheduled"
  private const val ICON_PX = 256

  fun post(context: Context, spec: NotifySpec) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
      ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) return
    ensureChannel(context)
    val open = Intent(context, MainActivity::class.java).apply {
      // 알림마다 다른 PendingIntent가 되게 (extra만 다르면 앞의 것을 덮어씀)
      action = "com.dilly311.sandcastle.NOTIFY_OPEN.${spec.id}"
      addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
      spec.openJson()?.let { putExtra(EXTRA_OPEN, it) }
    }
    val pi = PendingIntent.getActivity(context, spec.id, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    val b = NotificationCompat.Builder(context, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_sandcastle)
      .setContentTitle(spec.title)
      .setContentText(spec.body)
      .setStyle(NotificationCompat.BigTextStyle().bigText(spec.body))
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      .setAutoCancel(true)
      .setSilent(spec.silent)
      .setContentIntent(pi)
    loadIcon(spec.icon, spec.circle)?.let { b.setLargeIcon(it) }
    try {
      NotificationManagerCompat.from(context).notify(spec.id, b.build())
    } catch (_: SecurityException) {
    }
  }

  /** 그 시각에 띄우기 (정확한 알람 권한 없이 — 유휴 중에도 허용되지만 조금 늦을 수 있음). 재부팅해도 다시 걸게 기록해 둔다 */
  fun schedule(context: Context, spec: NotifySpec, atMs: Long) {
    if (atMs <= System.currentTimeMillis()) {
      post(context, spec)
      return
    }
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
      .putString(spec.id.toString(), JSONObject().put("spec", spec.toJson()).put("at", atMs).toString())
      .apply()
    setAlarm(context, spec, atMs)
  }

  fun cancel(context: Context, id: Int) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(id.toString()).apply()
    val alarm = context.getSystemService(AlarmManager::class.java)
    alarmIntent(context, id, null, PendingIntent.FLAG_NO_CREATE)?.let { alarm.cancel(it) }
    NotificationManagerCompat.from(context).cancel(id)
  }

  /** 알람이 울림: 기록을 지우고 띄운다 */
  internal fun fire(context: Context, intent: Intent) {
    val spec = NotifySpec.fromJson(intent.getStringExtra(EXTRA_SPEC)) ?: return
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(spec.id.toString()).apply()
    post(context, spec)
  }

  /** 재부팅 뒤 남은 예약을 다시 건다 (지난 것은 바로 띄움) */
  internal fun restore(context: Context) {
    val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    for ((_, v) in prefs.all) {
      try {
        val o = JSONObject(v as? String ?: continue)
        val spec = NotifySpec.fromJson(o.getString("spec")) ?: continue
        schedule(context, spec, o.getLong("at"))
      } catch (_: Exception) {
      }
    }
  }

  private fun setAlarm(context: Context, spec: NotifySpec, atMs: Long) {
    val pi = alarmIntent(context, spec.id, spec, PendingIntent.FLAG_UPDATE_CURRENT) ?: return
    context.getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, atMs, pi)
  }

  private fun alarmIntent(context: Context, id: Int, spec: NotifySpec?, flag: Int): PendingIntent? {
    val i = Intent(context, NotifyReceiver::class.java).apply {
      action = "com.dilly311.sandcastle.NOTIFY_FIRE.$id"
      spec?.let { putExtra(EXTRA_SPEC, it.toJson()) }
    }
    return PendingIntent.getBroadcast(context, id, i, PendingIntent.FLAG_IMMUTABLE or flag)
  }

  private fun ensureChannel(context: Context) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val nm = context.getSystemService(NotificationManager::class.java)
    if (nm.getNotificationChannel(CHANNEL_ID) == null) {
      nm.createNotificationChannel(NotificationChannel(CHANNEL_ID, "메시지·작업 알림", NotificationManager.IMPORTANCE_HIGH))
    }
  }

  /** 그림 파일을 알림 큰 아이콘 크기로 읽는다 (circle이면 동그랗게) */
  private fun loadIcon(path: String?, circle: Boolean): Bitmap? {
    if (path.isNullOrBlank() || !File(path).isFile) return null
    return try {
      val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeFile(path, bounds)
      var sample = 1
      while (bounds.outWidth / (sample * 2) >= ICON_PX && bounds.outHeight / (sample * 2) >= ICON_PX) sample *= 2
      val src = BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
      crop(src, circle)
    } catch (_: Exception) {
      null
    }
  }

  /** 가운데를 정사각형으로 잘라 ICON_PX로 (circle이면 동그랗게) */
  private fun crop(src: Bitmap, circle: Boolean): Bitmap {
    val side = minOf(src.width, src.height)
    val square = Bitmap.createBitmap(src, (src.width - side) / 2, (src.height - side) / 2, side, side)
    val scaled = Bitmap.createScaledBitmap(square, ICON_PX, ICON_PX, true)
    if (!circle) return scaled
    val out = Bitmap.createBitmap(ICON_PX, ICON_PX, Bitmap.Config.ARGB_8888)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { shader = BitmapShader(scaled, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP) }
    Canvas(out).drawCircle(ICON_PX / 2f, ICON_PX / 2f, ICON_PX / 2f, paint)
    return out
  }
}

/** 예약 알림이 울림 */
class NotifyReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    NotifyPoster.fire(context, intent)
  }
}

/** 재부팅 뒤 예약 알림 다시 걸기 */
class NotifyBootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    NotifyPoster.restore(context)
  }
}
