package com.dilly311.sandcastle.v3

import android.content.pm.PackageManager
import android.os.Build
import java.lang.ref.WeakReference
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** From Android 17 the app needs the person's yes before it may reach devices on the local network. */
object LocalNetwork {
  const val PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK"
  private const val FIRST_SDK = 37

  @Volatile var activity: WeakReference<MainActivity>? = null

  init {
    System.loadLibrary("sandcastle_lib")
    install()
  }

  fun ensureLoaded() = Unit

  @JvmStatic private external fun install()

  /** Asks once and waits. "granted", "ask" when it may be asked again, or "denied". */
  @JvmStatic
  fun ensure(): String {
    if (Build.VERSION.SDK_INT < FIRST_SDK) return "granted"
    val screen = activity?.get() ?: return "ask"
    if (screen.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED) return "granted"
    val done = CountDownLatch(1)
    var granted = false
    screen.requestLocalNetwork {
      granted = it
      done.countDown()
    }
    if (!done.await(2, TimeUnit.MINUTES)) return "ask"
    return when {
      granted -> "granted"
      screen.shouldShowRequestPermissionRationale(PERMISSION) -> "ask"
      else -> "denied"
    }
  }
}
