package net.e_xode.drover

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import java.io.IOException
import kotlin.concurrent.thread
import org.vosk.Model
import org.vosk.Recognizer

private const val RATE = 16_000
private const val READ = RATE / 10
private const val MIC_ATTEMPTS = 4
private const val MIC_PAUSE_MS = 300L
private const val HEARD = "heard"
private const val NO_MODEL = "keyword_model"
private const val NO_MICROPHONE = "keyword_microphone"

class KeywordWatcher(
  private val context: Context,
  private val keyword: String,
  private val ready: () -> Unit,
  private val ended: (String) -> Unit
) {
  private val main = Handler(Looper.getMainLooper())

  @Volatile
  private var asked: String? = null

  fun start() {
    thread(name = "keyword") {
      val ending = try {
        KeywordModel.using(context) { watch(it) }
      } catch (e: IOException) {
        NO_MODEL
      } catch (e: RuntimeException) {
        NO_MODEL
      } catch (e: LinkageError) {
        NO_MODEL
      }
      main.post { ended(ending) }
    }
  }

  fun stop(reason: String) {
    if (asked == null) asked = reason
  }

  private fun watch(model: Model): String {
    asked?.let { return it }
    val judge = KeywordJudge(keyword)
    return Recognizer(model, RATE.toFloat(), judge.grammar()).use { ears ->
      ears.setWords(true)
      val microphone = openMicrophone()
      if (microphone == null) {
        asked ?: NO_MICROPHONE
      } else {
        try {
          main.post(ready)
          hear(microphone, ears, judge)
        } finally {
          close(microphone)
        }
      }
    }
  }

  private fun hear(microphone: AudioRecord, ears: Recognizer, judge: KeywordJudge): String {
    val sound = ShortArray(READ)
    while (true) {
      asked?.let { return it }
      val count = microphone.read(sound, 0, sound.size)
      if (count < 0) return NO_MICROPHONE
      if (count == 0) continue
      val heard = if (ears.acceptWaveForm(sound, count)) judge.settled(ears.result) else judge.soFar(ears.partialResult)
      if (heard) return HEARD
    }
  }

  private fun openMicrophone(): AudioRecord? {
    repeat(MIC_ATTEMPTS) {
      if (asked != null) return null
      val next = newMicrophone()
      if (next != null && records(next)) return next
      next?.release()
      Thread.sleep(MIC_PAUSE_MS)
    }
    return null
  }

  @SuppressLint("MissingPermission")
  private fun newMicrophone(): AudioRecord? {
    val least = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
    return try {
      AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, maxOf(least, RATE))
    } catch (e: IllegalArgumentException) {
      null
    }
  }

  private fun records(microphone: AudioRecord): Boolean {
    if (microphone.state != AudioRecord.STATE_INITIALIZED) return false
    return try {
      microphone.startRecording()
      microphone.recordingState == AudioRecord.RECORDSTATE_RECORDING
    } catch (e: IllegalStateException) {
      false
    }
  }

  private fun close(microphone: AudioRecord) {
    try {
      microphone.stop()
    } catch (e: IllegalStateException) {
    }
    microphone.release()
  }
}
