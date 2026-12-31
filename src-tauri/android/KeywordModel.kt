package net.e_xode.drover

import android.content.Context
import java.io.File
import java.io.IOException
import java.util.concurrent.locks.ReentrantLock
import java.util.zip.ZipInputStream
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import org.vosk.LibVosk
import org.vosk.LogLevel
import org.vosk.Model

private const val ASSET = "keyword-model.zip"
private const val NAME = "vosk-model-small-fr-0.22"

internal object KeywordModel {
  private val turn = ReentrantLock()
  private var model: Model? = null

  fun <T> using(context: Context, act: (Model) -> T): T = turn.withLock {
    val ready = model ?: open(context).also { model = it }
    act(ready)
  }

  fun forget() {
    thread(name = "keyword-forget") {
      turn.withLock {
        model?.close()
        model = null
      }
    }
  }

  private fun open(context: Context): Model {
    val home = File(context.noBackupFilesDir, NAME)
    if (!home.isDirectory) unpack(context, home)
    LibVosk.setLogLevel(LogLevel.WARNINGS)
    try {
      return Model(home.path)
    } catch (e: IOException) {
      home.deleteRecursively()
      throw e
    }
  }

  private fun unpack(context: Context, home: File) {
    val part = File(context.noBackupFilesDir, "$NAME.part")
    part.deleteRecursively()
    ZipInputStream(context.assets.open(ASSET).buffered()).use { zip ->
      var entry = zip.nextEntry
      while (entry != null) {
        val target = File(part, entry.name)
        if (!target.canonicalPath.startsWith(part.canonicalPath + File.separator)) throw IOException("unexpected entry")
        if (entry.isDirectory) {
          target.mkdirs()
        } else {
          target.parentFile?.mkdirs()
          target.outputStream().use { zip.copyTo(it) }
        }
        entry = zip.nextEntry
      }
    }
    if (!File(part, NAME).renameTo(home)) throw IOException("the model could not be placed")
    part.deleteRecursively()
  }
}
