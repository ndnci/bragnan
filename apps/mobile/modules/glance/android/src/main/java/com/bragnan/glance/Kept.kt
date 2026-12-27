package com.bragnan.glance

import android.content.Context
import android.util.AtomicFile
import java.io.File
import java.io.IOException
import java.security.SecureRandom
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import org.json.JSONException
import org.json.JSONObject

/** A task of the coming days. Its title is there only when the person wants it on their widgets. */
internal class Task(val due: Long, val title: String?)

/** What the app saw the last time it was open (src/glance/look.ts). */
internal class Look(val at: Long, val waiting: Int, private val tasks: List<Task>) {
  /** Those due before the end of this day, the late ones with them, the oldest first. */
  fun today(): List<Task> {
    val end = LocalDate.now().plusDays(1).atStartOfDay(ZoneId.systemDefault()).toInstant()
    return tasks.filter { Instant.ofEpochSecond(it.due) < end }.sortedBy { it.due }
  }
}

/** What this phone keeps for its widgets, in the app's own folder, out of the backups that phones make. */
internal class Kept(context: Context) {
  private val look = AtomicFile(File(context.noBackupFilesDir, "glance-look.json"))
  private val key = AtomicFile(File(context.noBackupFilesDir, "glance-key"))

  fun look(): Look? =
    try {
      val o = JSONObject(read(look) ?: return null)
      val list = o.getJSONArray("tasks")
      val tasks = (0 until list.length()).map { i ->
        val t = list.getJSONObject(i)
        Task(t.getLong("due"), if (t.isNull("title")) null else t.getString("title"))
      }
      Look(o.getLong("at"), o.getInt("waiting"), tasks)
    } catch (_: JSONException) {
      // Left by another version of the app: it writes it again when it opens.
      null
    }

  fun keep(said: String?) = if (said == null) look.delete() else write(look, said)

  /**
   * What the links of the widgets carry, to be told from those of a web page: only a touch on a widget opens the
   * microphone or the camera.
   */
  fun key(): String = synchronized(Kept::class.java) {
    read(key)?.takeIf { it.length == 32 } ?: ByteArray(16)
      .also { SecureRandom().nextBytes(it) }
      .joinToString("") { "%02x".format(it) }
      .also { write(key, it) }
  }

  private fun read(file: AtomicFile): String? =
    try {
      file.readFully().decodeToString()
    } catch (_: IOException) {
      null
    }

  private fun write(file: AtomicFile, text: String) {
    val out = file.startWrite()
    try {
      out.write(text.encodeToByteArray())
      file.finishWrite(out)
    } catch (e: IOException) {
      file.failWrite(out)
      throw e
    }
  }
}
