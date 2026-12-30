package com.dilly311.sandcastle.v3

import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private const val A = "content://docs/a"
private const val B = "content://docs/b"

class EpubBridgeTest {
  @get:Rule val folder = TemporaryFolder()

  private class Crash : Error()
  private class Journal : RecoveryStore {
    var record: SafRecord? = null
    var retries = emptyList<WriteGrant>()
    var failSave: (SafRecord) -> Boolean = { false }
    var failQueue = false
    val history = mutableListOf<SafState>()
    override fun current() = record
    override fun save(record: SafRecord) {
      if (failSave(record)) throw IOException()
      this.record = record
      history.add(record.state)
    }
    override fun clear() { record = null }
    override fun pending() = retries
    override fun queue(grants: List<WriteGrant>) {
      if (failQueue) throw IOException()
      retries = grants
    }
  }

  private class Provider : SafGateway, SafOutput {
    val writes = mutableSetOf<String>()
    val releases = mutableListOf<String>()
    val deletes = mutableListOf<String>()
    val sent = mutableListOf<Byte>()
    var beforeTake = {}
    var afterTake = {}
    var opening = {}
    var writing = {}
    var forcing = {}
    var closing = {}
    var allowRelease = true
    var allowDelete = true
    var limit = 1024
    var zeros = 0
    var failAt = Int.MAX_VALUE
    var fdClosed = CountDownLatch(1)

    override fun hasWrite(uri: String) = uri in writes
    override fun takeWrite(uri: String) {
      beforeTake()
      writes.add(uri)
      afterTake()
    }
    override fun releaseWrite(uri: String) {
      releases.add(uri)
      if (!allowRelease) throw IOException()
      writes.remove(uri)
    }
    override fun delete(uri: String): Boolean {
      deletes.add(uri)
      return allowDelete
    }
    override fun open(uri: String): SafOutput { opening(); return this }
    override fun write(buffer: ByteBuffer): Int {
      writing()
      if (sent.size >= failAt) throw IOException()
      if (zeros-- > 0) return 0
      val n = minOf(limit, buffer.remaining())
      repeat(n) { sent.add(buffer.get()) }
      return n
    }
    override fun force() = forcing()
    override fun close() = closing()
    override fun closeFd() = fdClosed.countDown()
  }

  private val db = Journal()
  private val saf = Provider()
  private fun restart() = SafExport(db, saf, Clock { 42L })
  private val engine = restart()
  private fun open(bytes: Long = 3) = engine.create("book.epub", bytes) { A }
  private fun blocked(code: String, block: () -> Any?) {
    assertEquals(code, assertThrows(SafError::class.java) { block() }.code)
  }

  @Test fun preExistingAndFreshGrantsSurviveBothCrashWindows() {
    for (preExisting in listOf(false, true)) for (after in listOf(false, true)) {
      val db = Journal()
      val saf = Provider()
      if (preExisting) saf.writes.add(A)
      saf.beforeTake = {
        val r = checkNotNull(db.record)
        assertEquals(SafState.AcquiringPermission, r.state)
        assertEquals(preExisting, r.grant.hadPersistedWriteBefore)
        assertTrue(r.grant.acquisitionIntent)
        assertFalse(r.grant.ownedWriteGrant)
        if (!after) throw Crash()
      }
      saf.afterTake = { throw Crash() }
      assertThrows(Crash::class.java) { SafExport(db, saf).create("book", 1) { A } }
      val restarted = SafExport(db, saf)
      assertEquals("INTERRUPTED_CREATE", restarted.recovery()?.state?.reportCode)
      assertEquals(preExisting, A in saf.writes)
      assertEquals(if (!preExisting && after) listOf(A) else emptyList(), saf.releases)
      assertEquals(listOf(A), saf.deletes)
    }
  }

  @Test fun allNineStartupActionsAndProcessOnce() {
    val codes = listOf("INTERRUPTED_CREATE", "INTERRUPTED_EMPTY", "INTERRUPTED_PARTIAL", null,
      "WRITE_FAILED_CLEANUP", "UNCERTAIN_FINALIZING", "UNCERTAIN_CLOSING", "UNCERTAIN_CLOSING", null)
    assertEquals(9, SafState.values().size)
    SafState.values().forEachIndexed { index, state ->
      val db = Journal()
      val saf = Provider()
      saf.writes.add(A)
      db.record = SafRecord(WriteGrant(A, "a", false, true, index != 0), state, "book", 42)
      val restarted = SafExport(db, saf)
      restarted.recover()
      restarted.recover()
      assertEquals(state.name, codes[index], restarted.recovery()?.state?.reportCode)
      assertEquals(index < 5, saf.deletes == listOf(A))
      if (index >= 5) assertTrue(saf.deletes.isEmpty())
      assertEquals(listOf(A), saf.releases)
      if (codes[index] == null) assertNull(db.record)
      else {
        assertEquals(index >= 5, restarted.recovery()?.state?.protected)
        assertEquals(index < 5, restarted.recovery()?.partialDeleted)
        blocked("EPUB_RECOVERY_PENDING") { restarted.create("b", 1) { fail("picker"); B } }
        blocked("EPUB_RECOVERY_NOT_FOUND") { restarted.ack("other") }
        restarted.ack("a")
        assertNull(SafExport(db, saf).recovery())
      }
    }
  }

  @Test fun cancelCleanupFailureOnRestartIsReported() {
    db.record = SafRecord(WriteGrant(A, "a", false, true, true), SafState.CancelCleaning, "book", 42)
    saf.allowDelete = false
    assertEquals("CANCEL_CLEANUP_FAILED", engine.recovery()?.state?.reportCode)
    assertFalse(checkNotNull(engine.recovery()).partialDeleted)
  }

  @Test fun cancelWinsWhileOpeningOrLosesAfterFinalizing() {
    for (cancelFirst in listOf(true, false)) {
      val db = Journal()
      val saf = Provider()
      val engine = SafExport(db, saf)
      val entered = CountDownLatch(1)
      val go = CountDownLatch(1)
      val pause = { entered.countDown(); check(go.await(5, TimeUnit.SECONDS)) }
      if (cancelFirst) saf.opening = pause else saf.forcing = pause
      engine.create("a", 1) { A }
      val reply = AtomicReference<SafResult>()
      val writer = thread { reply.set(engine.write(A, byteArrayOf(1), true)) }
      try {
        assertTrue(entered.await(5, TimeUnit.SECONDS))
        val decision = engine.abort(A, "EPUB_CANCELLED")
        assertEquals(!cancelFirst, decision.alreadyPublishing)
        assertEquals(if (cancelFirst) SafState.CancelCleaning else SafState.Closing, db.record?.state)
      } finally {
        go.countDown()
        writer.join(5_000)
      }
      assertFalse(writer.isAlive)
      assertEquals(if (cancelFirst) "cancelled" else "saved", reply.get().kind)
      assertEquals(if (cancelFirst) listOf(A) else emptyList(), saf.deletes)
      assertEquals(!cancelFirst, SafState.Finalizing in db.history)
      assertEquals(cancelFirst, saf.sent.isEmpty())
    }
  }

  @Test fun finalizingMustBeDurableBeforeSendingLastChunk() {
    open()
    assertNull(engine.write(A, byteArrayOf(1, 2), false))
    db.failSave = { it.state == SafState.Finalizing }
    val result = checkNotNull(engine.write(A, byteArrayOf(3), true))
    assertEquals("failed", result.kind)
    assertEquals(listOf<Byte>(1, 2), saf.sent)
    assertTrue(result.partialDeleted)
    assertEquals(SafState.FailedCleaning, db.record?.state)
    assertEquals(listOf(A), saf.deletes)
  }

  @Test fun cancellationDuringANonFinalWriteClosesBeforeDeleting() {
    open()
    var closed = false
    saf.writing = { assertFalse(engine.abort(A, "EPUB_CANCELLED").alreadyPublishing) }
    saf.closing = { closed = true; assertTrue(saf.deletes.isEmpty()) }
    assertEquals("cancelled", engine.write(A, byteArrayOf(1), false)?.kind)
    assertTrue(closed)
    assertEquals(listOf(A), saf.deletes)
  }

  @Test fun closingAndSavedFailuresAreAlwaysUncertainAndNeverDeleted() {
    for (step in listOf("force", "close", "Closing", "Saved", "finalWrite")) {
      val db = Journal()
      val saf = Provider()
      val engine = SafExport(db, saf)
      engine.create("a", 1) { A }
      db.failSave = { it.state.name == step }
      if (step == "force") saf.forcing = { throw IOException() }
      if (step == "close") saf.closing = { throw IOException() }
      if (step == "finalWrite") saf.failAt = 0
      val result = checkNotNull(engine.write(A, byteArrayOf(1), true))
      assertEquals("savedUncertainState", result.kind)
      assertEquals(result.reportId, engine.recovery()?.reportId)
      SafExport(db, saf).recover()
      assertTrue(saf.deletes.isEmpty())
      assertEquals(listOf(A), saf.releases)
    }
  }

  @Test fun failedAtomicRenameLeavesEitherJournalIntact() {
    val dir = folder.newFolder()
    for (name in listOf("epub_saf_recovery.json", "epub_pending_perm_releases.json")) {
      RecoveryFiles(dir).replace(name, """{"ownedWriteGrant":true}""")
      val files = RecoveryFiles(dir) { _, _ -> false }
      assertThrows(IOException::class.java) { files.replace(name, "bad") }
      assertEquals("""{"ownedWriteGrant":true}""", files.read(name))
      assertFalse(dir.resolve("$name.tmp").exists())
    }
  }

  @Test fun failedStateWritePreservesPriorOwnershipAndReportsNonPersistence() {
    open()
    val prior = db.record
    db.failSave = { true }
    db.failQueue = true
    saf.allowRelease = false
    saf.allowDelete = false
    val result = checkNotNull(engine.write(A, byteArrayOf(1), false))
    assertFalse(result.recoveryPersisted)
    assertEquals(A, result.partialUri)
    assertEquals(prior, db.record)
    assertTrue(checkNotNull(db.record).grant.ownedWriteGrant)
    assertTrue(saf.sent.isEmpty())
    assertThrows(IOException::class.java) { engine.ack(checkNotNull(prior).reportId) }
    assertEquals(prior, db.record)
  }

  @Test fun postAckNonOverwriteGuardRetainsSaveAUntilQueueWorks() {
    open()
    saf.allowRelease = false
    db.failQueue = true
    saf.failAt = 0
    assertEquals("failed", engine.write(A, byteArrayOf(1), false)?.kind)
    val id = checkNotNull(engine.recovery()).reportId
    engine.ack(id)
    assertNull(engine.recovery())
    val prior = checkNotNull(db.record)
    assertTrue(prior.grant.ownedWriteGrant)
    blocked("EPUB_RECOVERY_PENDING") { engine.create("b", 1) { fail("picker"); B } }
    assertEquals(prior, db.record)
    val restarted = restart()
    blocked("EPUB_RECOVERY_PENDING") { restarted.create("b", 1) { B } }
    assertEquals(prior, db.record)
    db.failQueue = false
    assertEquals("open", restarted.create("b", 1) { B }.kind)
    assertEquals(listOf(prior.grant), db.retries)
    assertEquals(B, db.record?.uri)
  }

  @Test fun ackPreservesQueueAndStartupReconcilesBothJournals() {
    open()
    val owned = checkNotNull(db.record).grant
    saf.allowRelease = false
    engine.abort(A, "EPUB_IO_ERROR")
    val report = checkNotNull(engine.recovery())
    assertEquals(listOf(owned), db.retries)
    engine.ack(report.reportId)
    assertEquals(listOf(owned), db.retries)
    engine.create("b", 2) { B }
    saf.allowRelease = true
    saf.releases.clear()
    restart().recover()
    assertEquals(listOf(A, B), saf.releases)
    assertTrue(db.retries.isEmpty())
    assertTrue(saf.writes.isEmpty())
  }

  @Test fun reportDoesNotReleaseALaterWriteGrantForTheSameUri() {
    open()
    engine.abort(A, "EPUB_IO_ERROR")
    assertEquals(listOf(A), saf.releases)
    saf.writes.add(A)
    val restarted = restart()
    restarted.ack(checkNotNull(restarted.recovery()).reportId)
    restarted.create("b", 2) { B }
    assertTrue(A in saf.writes)
    assertEquals(listOf(A), saf.releases)
  }

  @Test fun failedAndCancelledDeleteFailuresExposeCleanupDetails() {
    for (cancel in listOf(false, true)) for (persist in listOf(false, true)) {
      val db = Journal()
      val saf = Provider()
      saf.allowDelete = false
      val engine = SafExport(db, saf)
      engine.create("a", 1) { A }
      db.failSave = { !persist }
      val result = checkNotNull(engine.abort(A, if (cancel) "EPUB_CANCELLED" else "EPUB_IO_ERROR").result)
      assertEquals(if (cancel) "cancelled" else "failed", result.kind)
      assertEquals(A, result.partialUri)
      assertFalse(result.partialDeleted)
      assertEquals("EPUB_DELETE_FAILED", result.deleteError)
      assertEquals(persist, result.recoveryPersisted)
    }
  }

  @Test(timeout = 15_000) fun stuckWorkerKeepsReservationThroughAckUntilItReallyExits() {
    val release = CountDownLatch(1)
    val entered = CountDownLatch(1)
    saf.forcing = { entered.countDown(); release.await() }
    val engine = SafExport(db, saf, timeoutMs = 250)
    engine.create("a", 1) { A }
    try {
      val result = checkNotNull(engine.write(A, byteArrayOf(1), true))
      assertEquals(0L, entered.count)
      assertTrue(result.watching)
      assertEquals(0L, saf.fdClosed.count)
      assertEquals("savedUncertainState", result.kind)
      engine.ack(checkNotNull(result.reportId))
      assertNull(engine.recovery())
      blocked("EPUB_BUSY") { engine.create("b", 1) { B } }
      blocked("EPUB_BUSY") { engine.reset() }
      assertTrue(saf.releases.isEmpty())
      assertTrue(saf.deletes.isEmpty())
    } finally {
      release.countDown()
    }
    engine.awaitIdle()
    assertEquals(listOf(A), saf.releases)
    assertTrue(saf.deletes.isEmpty())
    assertEquals("open", engine.create("b", 1) { B }.kind)
  }

  @Test fun oneByteWritesAndTransientZerosDeliverExactTotal() {
    saf.limit = 1
    saf.zeros = 2
    open()
    assertNull(engine.write(A, byteArrayOf(1, 2), false))
    assertEquals("saved", engine.write(A, byteArrayOf(3), true)?.kind)
    assertEquals(listOf<Byte>(1, 2, 3), saf.sent)
    assertEquals(listOf(SafState.AcquiringPermission, SafState.Created, SafState.Writing,
      SafState.Finalizing, SafState.Closing, SafState.Saved), db.history)
    assertNull(db.record)
    assertEquals(listOf(A), saf.releases)
  }

  @Test fun zeroProgressPartialExceptionAndWrongLengthNeverPublish() {
    for (mode in listOf("zeros", "exception", "short")) {
      val saf = Provider()
      val engine = SafExport(Journal(), saf)
      engine.create("a", 3) { A }
      saf.limit = 1
      if (mode == "zeros") saf.zeros = Int.MAX_VALUE
      if (mode == "exception") saf.failAt = 1
      val reply = checkNotNull(engine.write(A, byteArrayOf(1, 2), mode == "short"))
      assertEquals("failed", reply.kind)
      assertEquals(if (mode == "exception") 1 else 0, saf.sent.size)
      assertTrue(reply.partialDeleted)
      assertEquals(listOf(A), saf.deletes)
    }
  }

  @Test fun musicReadAndPreExistingWriteAreIsolatedEvenOnReset() {
    assertEquals(1, MUSIC_READ)
    assertEquals(2, EPUB_WRITE)
    assertEquals(0, MUSIC_READ and EPUB_WRITE)
    saf.writes.add(A)
    open()
    assertFalse(checkNotNull(db.record).grant.ownedWriteGrant)
    assertEquals("saved", engine.write(A, byteArrayOf(1, 2, 3), true)?.kind)
    db.retries = listOf(WriteGrant(A, "foreign", true, true, true))
    restart().reset()
    assertTrue(saf.releases.isEmpty())
    assertTrue(A in saf.writes)
  }

  @Test fun resetRequestQueuesAndRunPendingRetriesWithoutDeletingFinalizedBook() {
    open()
    saf.allowRelease = false
    saf.forcing = { throw IOException() }
    engine.write(A, byteArrayOf(1, 2, 3), true)
    engine.reset()
    assertNull(engine.recovery())
    assertNull(db.record)
    assertEquals(A, db.retries.single().uri)
    saf.allowRelease = true
    restart().reset()
    assertTrue(db.retries.isEmpty())
    assertTrue(saf.writes.isEmpty())
    assertTrue(saf.deletes.isEmpty())
  }

  @Test fun processOnceDoesNotRecoverAnActiveAttemptOnRecreation() {
    open()
    engine.recover()
    assertNull(engine.recovery())
    assertTrue(saf.deletes.isEmpty())
    assertEquals(SafState.Created, db.record?.state)
    blocked("EPUB_BUSY") { open() }
    val reply = checkNotNull(engine.abort(A, "EPUB_CANCELLED").result)
    assertTrue(reply.partialDeleted)
    assertNull(reply.partialUri)
    assertNull(reply.deleteError)
    assertNull(engine.recovery())
    assertNull(db.record)
  }
}
