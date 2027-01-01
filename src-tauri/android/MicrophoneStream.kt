package net.e_xode.drover

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.media.audiofx.AcousticEchoCanceler
import android.os.Handler
import android.os.Looper
import android.util.Base64
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread

private const val RATE = 16_000
private const val READ = RATE / 10
private const val MOST_BLOCKS = 6_100
private const val MIC_ATTEMPTS = 4
private const val MIC_PAUSE_MS = 300L
private const val NO_MICROPHONE = "microphone_unavailable"
private const val STOPPED = "stopped"

class MicrophoneStream(
  private val ready: () -> Unit,
  private val block: (String) -> Unit,
  private val ended: (String) -> Unit,
  private val free: Boolean = false,
  private val cancelled: Boolean = false
) {
  private val main = Handler(Looper.getMainLooper())

  @Volatile
  private var asked: String? = null

  private var canceller: AcousticEchoCanceler? = null

  fun start() {
    thread(name = "microphone") {
      val ending = try {
        record()
      } catch (e: RuntimeException) {
        NO_MICROPHONE
      }
      main.post { ended(ending) }
    }
  }

  fun stop(reason: String) {
    if (asked == null) asked = reason
  }

  private fun record(): String {
    val microphone = openMicrophone() ?: return asked ?: NO_MICROPHONE
    return try {
      main.post(ready)
      send(microphone)
    } finally {
      close(microphone)
    }
  }

  private fun send(microphone: AudioRecord): String {
    val sound = ShortArray(READ)
    var sent = 0
    while (sent < MOST_BLOCKS) {
      asked?.let { return it }
      val count = microphone.read(sound, 0, sound.size)
      if (count < 0) return NO_MICROPHONE
      if (count == 0) continue
      val pcm = encoded(sound, count)
      main.post { block(pcm) }
      if (!free) sent++
    }
    return STOPPED
  }

  private fun encoded(sound: ShortArray, count: Int): String {
    val bytes = ByteBuffer.allocate(count * 2).order(ByteOrder.LITTLE_ENDIAN)
    bytes.asShortBuffer().put(sound, 0, count)
    return Base64.encodeToString(bytes.array(), Base64.NO_WRAP)
  }

  private fun openMicrophone(): AudioRecord? {
    repeat(MIC_ATTEMPTS) {
      if (asked != null) return null
      val next = newMicrophone()
      if (next != null && cancelling(next) && records(next)) return next
      canceller?.release()
      canceller = null
      next?.release()
      Thread.sleep(MIC_PAUSE_MS)
    }
    return null
  }

  private fun cancelling(microphone: AudioRecord): Boolean {
    if (!cancelled) return true
    val made = AcousticEchoCanceler.create(microphone.audioSessionId) ?: return false
    canceller = made
    return try {
      made.setEnabled(true)
      made.getEnabled()
    } catch (e: IllegalStateException) {
      false
    }
  }

  @SuppressLint("MissingPermission")
  private fun newMicrophone(): AudioRecord? {
    val least = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
    val source = if (cancelled) MediaRecorder.AudioSource.VOICE_COMMUNICATION else MediaRecorder.AudioSource.VOICE_RECOGNITION
    return try {
      AudioRecord(source, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, maxOf(least, RATE))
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
    canceller?.release()
    microphone.release()
  }
}
