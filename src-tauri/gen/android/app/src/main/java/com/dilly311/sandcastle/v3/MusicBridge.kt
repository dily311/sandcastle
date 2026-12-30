package com.dilly311.sandcastle.v3

import android.content.Context
import android.content.Intent
import android.content.res.AssetFileDescriptor
import android.net.Uri
import android.os.Looper
import android.provider.DocumentsContract as Documents
import android.provider.OpenableColumns
import android.system.Os
import android.system.OsConstants
import androidx.activity.result.contract.ActivityResultContracts
import java.io.FileNotFoundException
import java.lang.ref.WeakReference
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/** Launchers must be registered before the Activity is started. */
class MusicPicker(private val owner: MainActivity) {
  private var pending: ((List<Uri>) -> Unit)? = null
  private val tree = owner.registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { finish(listOfNotNull(it)) }
  private val files = owner.registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { finish(it) }

  fun finish(items: List<Uri>) {
    val callback = pending
    pending = null
    callback?.invoke(items)
  }

  fun pick(folder: Boolean): List<Uri> {
    check(Looper.myLooper() != Looper.getMainLooper())
    val done = CountDownLatch(1)
    var selected = emptyList<Uri>()
    owner.runOnUiThread {
      if (pending != null || owner.isDestroyed) {
        done.countDown()
        return@runOnUiThread
      }
      pending = { selected = it; done.countDown() }
      runCatching {
        if (folder) tree.launch(null) else files.launch(arrayOf("audio/*", "video/webm"))
      }.onFailure { finish(emptyList()) }
    }
    check(done.await(5, TimeUnit.MINUTES))
    return selected
  }
}

// A persisted URI can carry both music READ and EPUB WRITE. Never release the union.
internal const val MUSIC_READ = Intent.FLAG_GRANT_READ_URI_PERMISSION

object MusicBridge {
  @JvmStatic private external fun install()
  @Volatile private var screen: WeakReference<MainActivity>? = null
  private lateinit var context: Context
  private val resolver get() = context.contentResolver
  private val opened = ConcurrentHashMap<String, AssetFileDescriptor>()

  fun attach(activity: MainActivity) {
    context = activity.applicationContext
    screen = WeakReference(activity)
    install()
  }

  fun detach(activity: MainActivity) {
    if (screen?.get() === activity) screen = null
  }

  private fun ui(block: (MainActivity) -> Unit) {
    val owner = checkNotNull(screen?.get())
    val work = FutureTask<Unit> {
      check(!owner.isDestroyed && screen?.get() === owner)
      block(owner)
    }
    owner.runOnUiThread(work)
    try { work.get(3, TimeUnit.SECONDS) } finally { work.cancel(false) }
  }

  private fun reconcilePersistedSafUris(keepUris: Set<String>) {
    for (grant in resolver.persistedUriPermissions) {
      if (grant.isReadPermission && grant.uri.toString() !in keepUris) {
        runCatching { resolver.releasePersistableUriPermission(grant.uri, MUSIC_READ) }
      }
    }
  }

  private fun releaseAllPersistedSafUris() = reconcilePersistedSafUris(emptySet())

  private fun pick(folder: Boolean): JSONArray {
    val result = JSONArray()
    val items = checkNotNull(screen?.get()).musicPicker.pick(folder)
    require(items.size <= 2000)
    for (uri in items.distinct()) {
      require(uri.scheme == "content")
      val doc = if (folder) Documents.buildDocumentUriUsingTree(uri, Documents.getTreeDocumentId(uri)) else uri
      val name = resolver.query(doc, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
      } ?: error("Missing name")
      result.put(JSONArray().put(uri.toString()).put(name))
    }
    return result
  }

  private fun children(tree: Uri, parent: String?): JSONArray {
    val dir = Documents.buildChildDocumentsUriUsingTree(tree, parent ?: Documents.getTreeDocumentId(tree))
    val columns = arrayOf(Documents.Document.COLUMN_DOCUMENT_ID, Documents.Document.COLUMN_DISPLAY_NAME, Documents.Document.COLUMN_MIME_TYPE)
    val result = JSONArray()
    checkNotNull(resolver.query(dir, columns, null, null, null)).use { cursor ->
      while (cursor.moveToNext()) {
        require(result.length() < 2500)
        val id = cursor.getString(0) ?: continue
        val name = cursor.getString(1) ?: continue
        val isDir = cursor.getString(2) == Documents.Document.MIME_TYPE_DIR
        result.put(JSONArray().put(id).put(Documents.buildDocumentUriUsingTree(tree, id).toString()).put(name).put(isDir))
      }
    }
    return result
  }

  private fun open(uri: Uri): JSONObject {
    val afd = try {
      resolver.openAssetFileDescriptor(uri, "r") ?: throw FileNotFoundException()
    } catch (_: FileNotFoundException) {
      return JSONObject().put("error", 404)
    } catch (_: SecurityException) {
      return JSONObject().put("error", 403)
    }
    try {
      val size = if (afd.declaredLength == AssetFileDescriptor.UNKNOWN_LENGTH) afd.parcelFileDescriptor.statSize else afd.declaredLength
      val seekable = size >= 0 && runCatching { Os.lseek(afd.fileDescriptor, afd.startOffset, OsConstants.SEEK_SET) }.isSuccess
      val id = UUID.randomUUID().toString()
      val result = JSONObject().put("id", id).put("length", if (size < 0) JSONObject.NULL else size).put("seekable", seekable)
      opened[id] = afd
      return result
    } catch (e: Throwable) {
      afd.close()
      throw e
    }
  }

  @JvmStatic fun read(id: String, start: Long, length: Int): ByteArray {
    val afd = checkNotNull(opened[id])
    require(start >= 0 && length in 0..(32 * 1024 * 1024))
    val fd = afd.fileDescriptor
    if (start != 0L) Os.lseek(fd, Math.addExact(afd.startOffset, start), OsConstants.SEEK_SET)
    val bytes = ByteArray(if (afd.declaredLength >= 0) minOf(length.toLong(), afd.declaredLength - start).toInt() else length)
    var used = 0
    while (used < bytes.size) {
      val read = Os.read(fd, bytes, used, bytes.size - used)
      if (read <= 0) break
      used += read
    }
    return if (used == bytes.size) bytes else bytes.copyOf(used)
  }

  @JvmStatic fun call(action: String, raw: String): String {
    val args = JSONObject(raw)
    fun uri() = Uri.parse(args.getString("uri")).also { require(it.scheme == "content") }
    when (action) {
      "pick" -> return pick(args.getBoolean("folder")).toString()
      "persist" -> resolver.takePersistableUriPermission(uri(), MUSIC_READ)
      "reconcile" -> {
        val keep = args.getJSONArray("keep")
        reconcilePersistedSafUris((0 until keep.length()).map { keep.getString(it) }.toSet())
      }
      "release" -> releaseAllPersistedSafUris()
      "children" -> return children(uri(), if (args.isNull("parent")) null else args.getString("parent")).toString()
      "open" -> return open(uri()).toString()
      "close" -> opened.remove(args.getString("id"))?.close()
      "youtube" -> ui { it.youtube.command(args) }
      "external" -> ui { it.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(args.getString("url")))) }
      else -> error("Unknown music operation")
    }
    return "null"
  }
}
