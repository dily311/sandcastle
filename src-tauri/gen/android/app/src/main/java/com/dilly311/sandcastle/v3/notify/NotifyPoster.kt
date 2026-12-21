package com.dilly311.sandcastle.v3.notify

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
import com.dilly311.sandcastle.v3.MainActivity
import com.dilly311.sandcastle.v3.R
import org.json.JSONObject
import java.io.File

data class NotifySpec(
  val id: Int,
  val title: String,
  val body: String,
  val icon: String?,
  val circle: Boolean,
  val silent: Boolean,
  val disguised: Boolean,
  val storyId: String?,
  val channel: String?,
) {
  fun toJson(): String = JSONObject()
    .put("id", id)
    .put("title", title)
    .put("body", body)
    .put("icon", icon ?: JSONObject.NULL)
    .put("circle", circle)
    .put("silent", silent)
    .put("disguised", disguised)
    .put("storyId", storyId ?: JSONObject.NULL)
    .put("channel", channel ?: JSONObject.NULL)
    .toString()

  fun openJson(): String? =
    if (storyId == null && channel == null) null
    else JSONObject()
      .put("storyId", storyId ?: JSONObject.NULL)
      .put("channel", channel ?: JSONObject.NULL)
      .toString()

  companion object {
    fun fromJson(raw: String?): NotifySpec? {
      if (raw == null) return null
      return try {
        val o = JSONObject(raw)
        NotifySpec(
          id = o.getInt("id"),
          title = o.optString("title"),
          body = o.optString("body"),
          icon = if (o.isNull("icon")) null else o.optString("icon"),
          circle = o.optBoolean("circle"),
          silent = o.optBoolean("silent"),
          disguised = o.optBoolean("disguised"),
          storyId = if (o.isNull("storyId")) null else o.optString("storyId"),
          channel = if (o.isNull("channel")) null else o.optString("channel"),
        )
      } catch (_: Exception) {
        null
      }
    }
  }
}

object NotifyPoster {
  private const val CHANNEL_NORMAL = "sandcastle-messages"
  private const val CHANNEL_DISGUISE = "sandcastle-disguise"
  const val EXTRA_OPEN = "sc_notify_open"
  private const val EXTRA_SPEC = "sc_notify_spec"
  private const val PREFS = "sc-v3-notify-scheduled"
  private const val ICON_PX = 256

  fun hasPermission(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
    return ContextCompat.checkSelfPermission(
      context,
      Manifest.permission.POST_NOTIFICATIONS,
    ) == PackageManager.PERMISSION_GRANTED
  }

  fun post(context: Context, spec: NotifySpec) {
    if (!hasPermission(context)) return
    val channelId = if (spec.disguised) CHANNEL_DISGUISE else CHANNEL_NORMAL
    ensureChannels(context)

    val open = Intent(context, MainActivity::class.java).apply {
      action = "com.dilly311.sandcastle.v3.NOTIFY_OPEN.${spec.id}"
      addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
      spec.openJson()?.let { putExtra(EXTRA_OPEN, it) }
    }
    val pi = PendingIntent.getActivity(
      context,
      spec.id,
      open,
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    val smallIcon = if (spec.disguised) R.drawable.ic_stat_disguise else R.drawable.ic_stat_sandcastle
    val category = if (spec.disguised) NotificationCompat.CATEGORY_REMINDER else NotificationCompat.CATEGORY_MESSAGE

    val builder = NotificationCompat.Builder(context, channelId)
      .setSmallIcon(smallIcon)
      .setContentTitle(spec.title)
      .setContentText(spec.body)
      .setStyle(NotificationCompat.BigTextStyle().bigText(spec.body))
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setCategory(category)
      .setAutoCancel(true)
      .setSilent(spec.silent)
      .setContentIntent(pi)

    if (spec.disguised) {
      val publicVer = NotificationCompat.Builder(context, channelId)
        .setSmallIcon(R.drawable.ic_stat_disguise)
        .setContentTitle(spec.title)
        .setContentText(spec.body)
        .setCategory(NotificationCompat.CATEGORY_REMINDER)
        .build()
      builder
        .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
        .setPublicVersion(publicVer)
    } else {
      builder.setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
    }

    loadIcon(spec.icon, spec.circle && !spec.disguised)?.let { builder.setLargeIcon(it) }

    try {
      NotificationManagerCompat.from(context).notify(spec.id, builder.build())
    } catch (_: SecurityException) {
    }
  }

  fun schedule(context: Context, spec: NotifySpec, atMs: Long) {
    if (atMs <= System.currentTimeMillis()) {
      post(context, spec)
      return
    }
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
      .putString(
        spec.id.toString(),
        JSONObject().put("spec", spec.toJson()).put("at", atMs).toString(),
      )
      .apply()
    setAlarm(context, spec, atMs)
  }

  fun cancel(context: Context, id: Int) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
      .remove(id.toString())
      .apply()
    val alarm = context.getSystemService(AlarmManager::class.java)
    alarmIntent(context, id, null, PendingIntent.FLAG_NO_CREATE)?.let { alarm.cancel(it) }
    NotificationManagerCompat.from(context).cancel(id)
  }

  internal fun fire(context: Context, intent: Intent) {
    val spec = NotifySpec.fromJson(intent.getStringExtra(EXTRA_SPEC)) ?: return
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
      .remove(spec.id.toString())
      .apply()
    post(context, spec)
  }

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
    context.getSystemService(AlarmManager::class.java)
      .setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, atMs, pi)
  }

  private fun alarmIntent(context: Context, id: Int, spec: NotifySpec?, flag: Int): PendingIntent? {
    val i = Intent(context, NotifyReceiver::class.java).apply {
      action = "com.dilly311.sandcastle.v3.NOTIFY_FIRE.$id"
      spec?.let { putExtra(EXTRA_SPEC, it.toJson()) }
    }
    return PendingIntent.getBroadcast(context, id, i, PendingIntent.FLAG_IMMUTABLE or flag)
  }

  private fun ensureChannels(context: Context) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val nm = context.getSystemService(NotificationManager::class.java) ?: return
    if (nm.getNotificationChannel(CHANNEL_NORMAL) == null) {
      nm.createNotificationChannel(
        NotificationChannel(CHANNEL_NORMAL, "메시지·작업 알림", NotificationManager.IMPORTANCE_HIGH),
      )
    }
    if (nm.getNotificationChannel(CHANNEL_DISGUISE) == null) {
      nm.createNotificationChannel(
        NotificationChannel(CHANNEL_DISGUISE, "일반 알림", NotificationManager.IMPORTANCE_HIGH),
      )
    }
  }

  private fun loadIcon(path: String?, circle: Boolean): Bitmap? {
    if (path.isNullOrBlank() || !File(path).isFile) return null
    return try {
      val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeFile(path, bounds)
      var sample = 1
      while (bounds.outWidth / (sample * 2) >= ICON_PX && bounds.outHeight / (sample * 2) >= ICON_PX) {
        sample *= 2
      }
      val src = BitmapFactory.decodeFile(
        path,
        BitmapFactory.Options().apply { inSampleSize = sample },
      ) ?: return null
      crop(src, circle)
    } catch (_: Exception) {
      null
    }
  }

  private fun crop(src: Bitmap, circle: Boolean): Bitmap {
    val side = minOf(src.width, src.height)
    val square = Bitmap.createBitmap(src, (src.width - side) / 2, (src.height - side) / 2, side, side)
    val scaled = Bitmap.createScaledBitmap(square, ICON_PX, ICON_PX, true)
    if (!circle) return scaled
    val out = Bitmap.createBitmap(ICON_PX, ICON_PX, Bitmap.Config.ARGB_8888)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      shader = BitmapShader(scaled, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
    }
    Canvas(out).drawCircle(ICON_PX / 2f, ICON_PX / 2f, ICON_PX / 2f, paint)
    return out
  }
}

class NotifyReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    NotifyPoster.fire(context, intent)
  }
}

class NotifyBootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    NotifyPoster.restore(context)
  }
}
