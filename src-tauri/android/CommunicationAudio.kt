package net.e_xode.drover

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

private const val SETTLING_MS = 2_000L

internal val PARTS_OF_THE_PHONE = setOf(
  AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
  AudioDeviceInfo.TYPE_BUILTIN_SPEAKER_SAFE,
  AudioDeviceInfo.TYPE_BUILTIN_EARPIECE,
  AudioDeviceInfo.TYPE_TELEPHONY
)

class CommunicationAudio(context: Context) {
  private val audio = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
  private val clock = Handler(Looper.getMainLooper())
  private var present = emptySet<Int>()
  private var speakerphoneWas = false
  private var leftAt: Long? = null

  var held = false
    private set

  private val plugged = object : AudioDeviceCallback() {
    override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) {
      if (addedDevices.any { it.isSink && it.id !in present && it.type !in PARTS_OF_THE_PHONE }) leave()
    }
  }

  fun enter() {
    if (held || taken()) return
    present = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { it.id }.toSet()
    audio.mode = AudioManager.MODE_IN_COMMUNICATION
    if (!selectSpeaker()) {
      audio.mode = AudioManager.MODE_NORMAL
      return
    }
    held = true
    audio.registerAudioDeviceCallback(plugged, clock)
  }

  fun leave() {
    if (!held) return
    held = false
    leftAt = SystemClock.elapsedRealtime()
    audio.unregisterAudioDeviceCallback(plugged)
    releaseSpeaker()
    audio.mode = AudioManager.MODE_NORMAL
  }

  private fun taken(): Boolean {
    val mode = audio.mode
    if (mode == AudioManager.MODE_NORMAL) return false
    val ours = leftAt?.let { SystemClock.elapsedRealtime() - it < SETTLING_MS } == true
    return !(mode == AudioManager.MODE_IN_COMMUNICATION && ours)
  }

  @Suppress("DEPRECATION")
  private fun selectSpeaker(): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      val speaker = audio.availableCommunicationDevices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
        ?: return false
      return try {
        audio.setCommunicationDevice(speaker)
      } catch (e: IllegalArgumentException) {
        false
      }
    }
    speakerphoneWas = audio.isSpeakerphoneOn
    audio.isSpeakerphoneOn = true
    return true
  }

  @Suppress("DEPRECATION")
  private fun releaseSpeaker() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      audio.clearCommunicationDevice()
    } else {
      audio.isSpeakerphoneOn = speakerphoneWas
    }
  }
}
