package com.dilly311.sandcastle.v3

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import java.io.Closeable
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject

internal interface FileStore {
  fun read(name: String): String?
  fun replace(name: String, value: String)
  fun remove(name: String)
}

internal class RecoveryFiles(
  private val dir: File,
  private val rename: (File, File) -> Boolean = File::renameTo,
) : FileStore {
  override fun read(name: String) = File(dir, name).takeIf { it.exists() }?.readText()

  override fun replace(name: String, value: String) {
    val tmp = File(dir, "$name.tmp")
    try {
      FileOutputStream(tmp).use {
        it.write(value.toByteArray())
        it.fd.sync()
      }
      // Same-directory rename(2) on Android. Never unlink the destination first.
      if (!rename(tmp, File(dir, name))) throw IOException("Recovery rename failed")
    } finally {
      tmp.delete()
    }
  }

  override fun remove(name: String) {
    val file = File(dir, name)
    if (!file.delete() && file.exists()) throw IOException("Recovery removal failed")
    File(dir, "$name.tmp").delete()
  }
}

internal fun interface Clock { fun nowMs(): Long }

internal interface SafOutput : Closeable {
  fun write(buffer: ByteBuffer): Int
  fun force()
  fun closeFd()
}

internal interface SafGateway {
  fun hasWrite(uri: String): Boolean
  fun takeWrite(uri: String)
  fun releaseWrite(uri: String)
  fun delete(uri: String): Boolean
  fun open(uri: String): SafOutput
}

internal enum class SafState(val reportCode: String?, val protected: Boolean = false) {
  AcquiringPermission("INTERRUPTED_CREATE"),
  Created("INTERRUPTED_EMPTY"),
  Writing("INTERRUPTED_PARTIAL"),
  CancelCleaning("CANCEL_CLEANUP_FAILED"),
  FailedCleaning("WRITE_FAILED_CLEANUP"),
  Finalizing("UNCERTAIN_FINALIZING", true),
  Closing("UNCERTAIN_CLOSING", true),
  UncertainClosing("UNCERTAIN_CLOSING", true),
  Saved(null, true),
}

internal data class WriteGrant(
  val uri: String,
  val attemptId: String,
  val hadPersistedWriteBefore: Boolean,
  val acquisitionIntent: Boolean,
  val ownedWriteGrant: Boolean,
)

internal data class SafRecord(
  val grant: WriteGrant,
  val state: SafState,
  val displayName: String,
  val createdAtMs: Long,
  val partialDeleted: Boolean = false,
  val acknowledged: Boolean = false,
) {
  val uri get() = grant.uri
  val reportId get() = grant.attemptId
  val needsReport get() = !acknowledged && state.reportCode != null &&
    !(state == SafState.CancelCleaning && partialDeleted)
}

internal interface RecoveryStore {
  fun current(): SafRecord?
  fun save(record: SafRecord)
  fun clear()
  fun pending(): List<WriteGrant>
  fun queue(grants: List<WriteGrant>)
}

internal class SafError(val code: String) : IOException(code)
internal data class SafResult(
  val kind: String,
  val uri: String? = null,
  val code: String? = null,
  val reportId: String? = null,
  val partialDeleted: Boolean = false,
  val recoveryPersisted: Boolean = false,
  val watching: Boolean = false,
) {
  val partialUri get() = uri?.takeIf { !partialDeleted && (kind == "failed" || kind == "cancelled") }
  val deleteError get() = partialUri?.let { "EPUB_DELETE_FAILED" }
}

internal data class CancelDecision(val alreadyPublishing: Boolean, val result: SafResult?)

/** One process-wide journal. Only the worker touches the channel. The monitor
 * serializes journal transitions, never the provider's channel write or force. */
internal class SafExport(
  private val store: RecoveryStore,
  private val saf: SafGateway,
  private val clock: Clock = Clock(System::currentTimeMillis),
  private val timeoutMs: Long = 30_000,
) {
  private class Attempt(var record: SafRecord, val expected: Long) {
    var totalWrittenBytes = 0L
    @Volatile var output: SafOutput? = null
    @Volatile var timedOut = false
    var running = false
    val finished = CountDownLatch(1)
  }

  private var active: Attempt? = null
  private var picking = false
  private var recoveryRanInProcess = false
  private var report: SafRecord? = null

  private fun release(g: WriteGrant): Boolean {
    if (g.hadPersistedWriteBefore || !g.ownedWriteGrant) return true
    return runCatching {
      if (saf.hasWrite(g.uri)) saf.releaseWrite(g.uri)
      !saf.hasWrite(g.uri)
    }.getOrDefault(false)
  }

  private fun retryQueue() {
    val grants = store.pending()
    val left = grants.filterNot(::release)
    if (left != grants) runCatching { store.queue(left) }
  }

  private fun releaseOrQueue(record: SafRecord): Boolean {
    val g = record.grant
    // A crash between take() and Created leaves intent as the only evidence.
    val owned = if (record.state == SafState.AcquiringPermission && g.acquisitionIntent && !g.hadPersistedWriteBefore)
      g.copy(ownedWriteGrant = true) else g
    if (release(owned)) return true
    return runCatching {
      val pending = store.pending()
      if (owned !in pending) store.queue(pending + owned)
    }.isSuccess
  }

  private fun delete(record: SafRecord): SafRecord {
    check(!record.state.protected)
    return if (record.partialDeleted) record else record.copy(
      partialDeleted = runCatching { saf.delete(record.uri) }.getOrDefault(false),
    )
  }

  // Keep a report even if releasing its grant succeeded. If both release and
  // queue fail, the journal itself is the last durable owner of that grant.
  private fun settle(record: SafRecord): Boolean {
    val safe = releaseOrQueue(record)
    // After release the URI might be granted again by another feature.
    // After queueing, only the retry entry still owns the permission.
    val retained = if (!safe) record else record.copy(
      grant = record.grant.copy(acquisitionIntent = false, ownedWriteGrant = false),
    )
    report = retained.takeIf { it.needsReport }
    if (safe && report == null && runCatching { store.clear() }.isSuccess) return false
    return runCatching {
      if (store.current() != retained) store.save(retained)
    }.isSuccess
  }

  @Synchronized fun recover() {
    if (recoveryRanInProcess) return
    val record = try {
      retryQueue()
      store.current()
    } catch (_: Exception) {
      throw SafError("EPUB_RECOVERY_PENDING")
    }
    if (record != null) {
      settle(if (record.state.protected || record.acknowledged) record else delete(record))
    }
    recoveryRanInProcess = true
  }

  @Synchronized fun recovery(): SafRecord? {
    recover()
    return report
  }

  @Synchronized fun ack(id: String) {
    val r = recovery()?.takeIf { it.reportId == id } ?: throw SafError("EPUB_RECOVERY_NOT_FOUND")
    val acknowledged = r.copy(acknowledged = true)
    store.save(acknowledged)
    active?.takeIf { it.record.reportId == id }?.record = acknowledged
    report = null
  }

  @Synchronized fun reset() {
    if (active != null || picking) throw SafError("EPUB_BUSY")
    recover()
    retryQueue()
    store.current()?.let {
      if (!releaseOrQueue(it)) throw SafError("EPUB_RECOVERY_PENDING")
    }
    store.clear()
    report = null
  }

  @Synchronized private fun reservePicker() {
    if (active != null || picking) throw SafError("EPUB_BUSY")
    recover()
    if (report != null) throw SafError("EPUB_RECOVERY_PENDING")
    try {
      store.current()?.let {
        if (!releaseOrQueue(it)) throw SafError("EPUB_RECOVERY_PENDING")
        store.clear()
      }
    } catch (_: Exception) {
      throw SafError("EPUB_RECOVERY_PENDING")
    }
    picking = true
  }

  fun create(name: String, bytes: Long, pick: () -> String?): SafResult {
    require(bytes > 0)
    reservePicker()
    try {
      val uri = pick() ?: return SafResult("cancelled", partialDeleted = true)
      require(uri.startsWith("content://"))
      synchronized(this) {
        val before = runCatching { saf.hasWrite(uri) }.getOrNull()
        // Unknown ownership fails closed: never take or release on a failed snapshot.
        val grant = WriteGrant(uri, UUID.randomUUID().toString(), before ?: true, before != null, false)
        val a = Attempt(SafRecord(grant, SafState.AcquiringPermission, name, clock.nowMs()), bytes)
        active = a
        var taking = false
        try {
          store.save(a.record)
          check(before != null)
          taking = true
          saf.takeWrite(uri)
          check(saf.hasWrite(uri))
          a.record = a.record.copy(grant = grant.copy(ownedWriteGrant = !before))
          transition(a, SafState.Created)
          return SafResult("open", uri)
        } catch (_: Exception) {
          // take() can throw after persisting. Preserve intent through cleanup.
          if (taking && before == false) {
            a.record = a.record.copy(grant = grant.copy(ownedWriteGrant = true))
          }
          return cleanup(a, "EPUB_IO_ERROR")
        }
      }
    } finally {
      synchronized(this) { picking = false }
    }
  }

  private fun transition(a: Attempt, state: SafState) {
    check(!a.record.state.protected || state.protected)
    val next = a.record.copy(state = state)
    store.save(next)
    a.record = next
  }

  private fun finish(a: Attempt) {
    active = null
    a.finished.countDown()
  }

  fun awaitIdle() {
    synchronized(this) { active?.finished }?.await()
  }

  private fun cleanup(a: Attempt, code: String): SafResult {
    val cancelled = code == "EPUB_CANCELLED"
    check(!a.record.state.protected)
    val state = if (cancelled) SafState.CancelCleaning else SafState.FailedCleaning
    a.record = a.record.copy(state = state)
    runCatching { store.save(a.record) }
    val record = delete(a.record)
    val persisted = settle(record)
    finish(a)
    return SafResult(if (cancelled) "cancelled" else "failed", record.uri, code,
      partialDeleted = record.partialDeleted, recoveryPersisted = persisted)
  }

  private fun uncertain(a: Attempt, watching: Boolean): SafResult {
    a.record = a.record.copy(state = SafState.UncertainClosing)
    report = a.record
    runCatching { store.save(a.record) }
    if (!watching) {
      settle(a.record)
      finish(a)
    }
    return SafResult("savedUncertainState", a.record.uri, reportId = a.record.reportId, watching = watching)
  }

  private fun attempt(uri: String) = active?.takeIf { it.record.uri == uri } ?: throw SafError("EPUB_IO_ERROR")

  fun abort(uri: String, code: String): CancelDecision {
    val a = synchronized(this) {
      val current = attempt(uri)
      if (current.record.state.protected) return CancelDecision(true, null)
      val state = if (code == "EPUB_CANCELLED") SafState.CancelCleaning else SafState.FailedCleaning
      current.record = current.record.copy(state = state)
      runCatching { store.save(current.record) }
      if (current.running) return CancelDecision(false, null)
      current.running = true
      current
    }
    return CancelDecision(false, runWorker(a, null, false, code))
  }

  fun write(uri: String, bytes: ByteArray, last: Boolean): SafResult? {
    val a = synchronized(this) {
      val current = attempt(uri)
      if (current.running || current.record.state.protected) throw SafError("EPUB_BUSY")
      current.running = true
      current
    }
    return runWorker(a, bytes, last, null)
  }

  private fun send(a: Attempt, bytes: ByteArray, last: Boolean) {
    val out = a.output ?: saf.open(a.record.uri).also { a.output = it }
    synchronized(this) {
      check(!a.timedOut && a.record.state in listOf(SafState.Created, SafState.Writing))
      check(a.totalWrittenBytes + bytes.size <= a.expected)
      check(last == (a.totalWrittenBytes + bytes.size == a.expected))
      if (last) transition(a, SafState.Finalizing)
      else if (a.record.state != SafState.Writing) transition(a, SafState.Writing)
    }
    val buffer = ByteBuffer.wrap(bytes)
    var zeros = 0
    while (buffer.hasRemaining()) {
      check(!a.timedOut)
      val before = buffer.remaining()
      val n = out.write(buffer)
      check(n >= 0 && before - buffer.remaining() == n)
      if (n == 0) {
        if (++zeros > 16) throw IOException("No write progress")
        Thread.yield()
      } else {
        zeros = 0
        a.totalWrittenBytes += n
      }
    }
    if (last) {
      synchronized(this) {
        check(!a.timedOut && a.totalWrittenBytes == a.expected)
        transition(a, SafState.Closing)
      }
      out.force()
    }
  }

  private fun runWorker(a: Attempt, bytes: ByteArray?, last: Boolean, abortCode: String?): SafResult? {
    var ok = false
    val worker = thread(name = "epub-saf") {
      try {
        if (bytes != null) send(a, bytes, last)
        ok = true
      } catch (_: Exception) {
        ok = false
      } finally {
        if (!ok || last || bytes == null || a.timedOut) {
          if (runCatching { a.output?.close() }.isFailure) ok = false
        }
      }
    }
    worker.join(timeoutMs)
    if (worker.isAlive) {
      a.timedOut = true
      val closer = thread(name = "epub-fd-close") { runCatching { a.output?.closeFd() } }
      worker.join(5_000)
      if (worker.isAlive || closer.isAlive) {
        synchronized(this) {
          val result = uncertain(a, true)
          thread(name = "epub-join") {
            worker.join()
            closer.join()
            synchronized(this) {
              settle(a.record)
              finish(a)
            }
          }
          return result
        }
      }
    }
    synchronized(this) {
      val state = a.record.state
      if (a.timedOut || (!ok && state.protected)) return uncertain(a, false)
      val cancelling = state == SafState.CancelCleaning
      if (!ok || abortCode != null) {
        return cleanup(a, if (cancelling) "EPUB_CANCELLED" else abortCode ?: "EPUB_IO_ERROR")
      }
      if (last) {
        try {
          transition(a, SafState.Saved)
        } catch (_: Exception) {
          return uncertain(a, false)
        }
        settle(a.record)
        finish(a)
        return SafResult("saved", a.record.uri)
      }
      if (!cancelling && state != SafState.FailedCleaning) {
        a.running = false
        return null
      }
    }
    // Cancel won during a non-final write. Close under the same watchdog
    // before deleting the partial document, outside the journal monitor.
    return runWorker(a, null, false, "EPUB_IO_ERROR")
  }
}

private class JsonRecovery(private val files: FileStore) : RecoveryStore {
  private val journal = "epub_saf_recovery.json"
  private val retries = "epub_pending_perm_releases.json"

  private fun WriteGrant.json() = JSONObject()
    .put("uri", uri).put("attemptId", attemptId)
    .put("hadPersistedWriteBefore", hadPersistedWriteBefore)
    .put("acquisitionIntent", acquisitionIntent).put("ownedWriteGrant", ownedWriteGrant)

  private fun JSONObject.grant() = WriteGrant(
    getString("uri").also { require(it.startsWith("content://")) },
    getString("attemptId"), getBoolean("hadPersistedWriteBefore"),
    getBoolean("acquisitionIntent"), getBoolean("ownedWriteGrant"),
  )

  override fun current() = files.read(journal)?.let {
    with(JSONObject(it)) {
      SafRecord(grant(), SafState.valueOf(getString("state")), getString("displayName"),
        getLong("createdAtMs"), getBoolean("partialDeleted"), getBoolean("acknowledged"))
    }
  }

  override fun save(record: SafRecord) = with(record) {
    files.replace(journal, grant.json().put("state", state.name).put("displayName", displayName)
      .put("createdAtMs", createdAtMs).put("partialDeleted", partialDeleted)
      .put("acknowledged", acknowledged).toString())
  }

  override fun clear() = files.remove(journal)

  override fun pending(): List<WriteGrant> {
    val array = JSONArray(files.read(retries) ?: return emptyList())
    return List(array.length()) { array.getJSONObject(it).grant() }
  }

  override fun queue(grants: List<WriteGrant>) {
    if (grants.isEmpty()) return files.remove(retries)
    val array = JSONArray()
    grants.forEach { array.put(it.json()) }
    files.replace(retries, array.toString())
  }
}

internal const val EPUB_WRITE = Intent.FLAG_GRANT_WRITE_URI_PERMISSION

private class AndroidSaf(private val resolver: ContentResolver) : SafGateway {
  override fun hasWrite(uri: String) =
    resolver.persistedUriPermissions.any { it.isWritePermission && it.uri.toString() == uri }

  override fun takeWrite(uri: String) = resolver.takePersistableUriPermission(Uri.parse(uri), EPUB_WRITE)
  override fun releaseWrite(uri: String) = resolver.releasePersistableUriPermission(Uri.parse(uri), EPUB_WRITE)
  override fun delete(uri: String) = DocumentsContract.deleteDocument(resolver, Uri.parse(uri))

  override fun open(uri: String): SafOutput {
    val fd = resolver.openFileDescriptor(Uri.parse(uri), "wt") ?: throw IOException()
    val stream = ParcelFileDescriptor.AutoCloseOutputStream(fd)
    return object : SafOutput {
      override fun write(buffer: ByteBuffer) = stream.channel.write(buffer)
      override fun force() = stream.channel.force(true)
      override fun closeFd() = fd.close()
      override fun close() = stream.close()
    }
  }
}

object EpubBridge {
  @JvmStatic private external fun install()
  @Volatile private var screen: WeakReference<MainActivity>? = null
  private lateinit var engine: SafExport

  // The result launcher is activity-scoped, but its waiter survives recreation.
  private class Picker {
    val done = CountDownLatch(1)
    var uri: String? = null
    var failed = false
  }
  private val picker = AtomicReference<Picker?>()

  fun attach(activity: MainActivity) {
    screen = WeakReference(activity)
    if (::engine.isInitialized) return
    val context = activity.applicationContext
    engine = SafExport(JsonRecovery(RecoveryFiles(context.filesDir)), AndroidSaf(context.contentResolver))
    install()
    thread(name = "epub-recover") { runCatching { engine.recover() } }
  }

  fun detach(activity: MainActivity) {
    if (screen?.get() !== activity) return
    screen = null
    if (!activity.isChangingConfigurations) picked(null)
  }

  fun picked(uri: Uri?) {
    val pending = picker.getAndSet(null) ?: return
    pending.uri = uri?.toString()
    pending.done.countDown()
  }

  private fun pick(name: String): String? {
    check(Looper.myLooper() != Looper.getMainLooper())
    val owner = checkNotNull(screen?.get())
    val request = Picker()
    check(picker.compareAndSet(null, request))
    try {
      owner.runOnUiThread {
        if (picker.get() !== request) return@runOnUiThread
        runCatching {
          val current = checkNotNull(screen?.get())
          check(!current.isDestroyed)
          current.epubPicker.launch(Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("application/epub+zip")
            .addFlags(EPUB_WRITE or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            .putExtra(Intent.EXTRA_TITLE, name))
        }.onFailure {
          request.failed = true
          picked(null)
        }
      }
      request.done.await()
      check(!request.failed)
      return request.uri
    } finally {
      picker.compareAndSet(request, null)
    }
  }

  private fun SafRecord.json() = JSONObject()
    .put("reportId", reportId).put("state", state.name).put("displayName", displayName)
    .put("uri", uri).put("outcomeCode", state.reportCode).put("partialDeleted", partialDeleted)
    .put("autoDeleteBlocked", state.protected).put("createdAtMs", createdAtMs.toString())

  private fun SafResult.json(): JSONObject {
    if (kind == "open") return JSONObject().put("uri", uri)
    val outcome = JSONObject().put("kind", kind)
    when (kind) {
      "saved" -> outcome.put("pathOrUri", uri)
      "savedUncertainState" -> outcome.put("reportId", reportId).put("uri", uri)
      "failed", "cancelled" -> {
        outcome.put("partialUri", partialUri ?: JSONObject.NULL).put("partialDeleted", partialDeleted)
          .put("deleteError", deleteError ?: JSONObject.NULL).put("recoveryPersisted", recoveryPersisted)
        if (kind == "failed") outcome.put("code", code).put("uri", uri).put("partial", !partialDeleted)
      }
    }
    return JSONObject().put("outcome", outcome).put("watching", watching)
  }

  private inline fun reply(block: () -> Any?): String = try {
    JSONObject().put("ok", block() ?: JSONObject.NULL).toString()
  } catch (e: Exception) {
    JSONObject().put("error", (e as? SafError)?.code ?: "EPUB_IO_ERROR").toString()
  }

  @JvmStatic fun writeChunk(uri: String, data: ByteArray, last: Boolean): String =
    reply { engine.write(uri, data, last)?.json() }

  @JvmStatic fun call(action: String, raw: String): String = reply {
    val args = JSONObject(raw)
    when (action) {
      "create" -> {
        val name = args.getString("name")
        engine.create(name, args.getLong("bytes")) { pick(name) }.json()
      }
      "abort" -> {
        val decision = engine.abort(args.getString("uri"), args.getString("code"))
        decision.result?.json() ?: JSONObject().put("alreadyPublishing", decision.alreadyPublishing)
      }
      "recovery" -> engine.recovery()?.json()
      "ack" -> { engine.ack(args.getString("reportId")); null }
      "awaitIdle" -> { engine.awaitIdle(); null }
      "reset" -> { engine.reset(); null }
      else -> throw SafError("EPUB_IO_ERROR")
    }
  }
}
