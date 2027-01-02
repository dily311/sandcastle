package com.dilly311.sandcastle.v3.notify

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import com.dilly311.sandcastle.v3.SecretBox
import org.json.JSONArray

/** The engine without a screen. It answers with the notifications to show. */
object Away {
  init {
    System.loadLibrary("sandcastle_lib")
  }

  @JvmStatic external fun look(dir: String): String?
  @JvmStatic external fun stop()

  private const val JOB = 1
  // The shortest Android allows.
  private const val EVERY_MS = 15 * 60_000L

  fun watch(context: Context, on: Boolean) {
    val jobs = context.getSystemService(JobScheduler::class.java) ?: return
    if (!on) return jobs.cancel(JOB)
    // Asking again would start the wait from the beginning.
    if (jobs.allPendingJobs.any { it.id == JOB }) return
    jobs.schedule(
      JobInfo.Builder(JOB, ComponentName(context, AwayJob::class.java))
        .setPeriodic(EVERY_MS)
        .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
        .setPersisted(true)
        .build(),
    )
  }
}

class AwayJob : JobService() {
  override fun onStartJob(params: JobParameters): Boolean {
    Thread {
      runCatching {
        SecretBox.ensure()
        val shown = JSONArray(Away.look(filesDir.absolutePath) ?: "[]")
        for (i in 0 until shown.length()) {
          NotifySpec.fromJson(shown.getJSONObject(i).toString())?.let { NotifyPoster.post(applicationContext, it) }
        }
      }
      jobFinished(params, false)
    }.start()
    return true
  }

  override fun onStopJob(params: JobParameters): Boolean {
    Away.stop()
    return false
  }
}
