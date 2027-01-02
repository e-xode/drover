package net.e_xode.drover

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.audiofx.AcousticEchoCanceler
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.speech.tts.Voice
import java.util.Locale

private const val ENGINE_WAIT_MS = 10_000L
private const val START_WAIT_MS = 10_000L
private const val END_WAIT_MS = 30_000L
private const val SLOWEST_CHARACTER_MS = 200L
private val HEADSETS = setOf(
  AudioDeviceInfo.TYPE_WIRED_HEADSET,
  AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
  AudioDeviceInfo.TYPE_USB_HEADSET,
  AudioDeviceInfo.TYPE_BLE_HEADSET
)

enum class Spoken { ENDED, UNAVAILABLE, FAILED }

class Output(val kind: String, val cancels: Boolean, val name: String)

private class Turn(val pieces: List<String>, val done: (Spoken) -> Unit) {
  var at = 0
  var id = ""
}

class Speaking(private val context: Context) {
  private val clock = Handler(Looper.getMainLooper())
  private val audio = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
  private val attributes = AudioAttributes.Builder()
    .setUsage(AudioAttributes.USAGE_MEDIA)
    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
    .build()
  private val focusChanged = AudioManager.OnAudioFocusChangeListener { change ->
    if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) hush()
  }
  private var focus: AudioFocusRequest? = null
  private var engine: TextToSpeech? = null
  private var ready = false
  private val waiting = mutableListOf<() -> Unit>()
  private var turn: Turn? = null
  private var count = 0
  private val stalled = Runnable {
    val current = turn
    if (current != null) {
      engine?.stop()
      discard()
      finish(current, Spoken.FAILED)
    }
  }

  private val progress = object : UtteranceProgressListener() {
    override fun onStart(utteranceId: String?) {
      clock.post { started(utteranceId) }
    }

    override fun onDone(utteranceId: String?) {
      clock.post { ended(utteranceId) }
    }

    @Deprecated("Deprecated in Java")
    override fun onError(utteranceId: String?) {
      clock.post { failed(utteranceId) }
    }

    override fun onError(utteranceId: String?, errorCode: Int) {
      clock.post { failed(utteranceId) }
    }

    override fun onStop(utteranceId: String?, interrupted: Boolean) {
      clock.post { stopped(utteranceId) }
    }
  }

  fun speak(text: String, language: String?, done: (Spoken) -> Unit) {
    hush()
    val pieces = pieces(text)
    if (pieces.isEmpty()) return done(Spoken.ENDED)
    val next = Turn(pieces, done)
    turn = next
    withEngine { if (turn === next) begin(next, localeFor(language)) }
  }

  fun hush() {
    val current = turn ?: return
    if (ready) engine?.stop()
    finish(current, Spoken.ENDED)
  }

  fun available(answer: (Boolean) -> Unit) {
    withEngine { answer(ready) }
  }

  fun output(): Output {
    val devices = routed()
    val device = devices.firstOrNull { it.type in HEADSETS }
      ?: devices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP }
      ?: devices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
      ?: devices.firstOrNull()
    val kind = when {
      device == null -> "unknown"
      device.type in HEADSETS -> "headset"
      else -> "speakers"
    }
    return Output(kind, AcousticEchoCanceler.isAvailable(), device?.productName?.toString().orEmpty())
  }

  private fun routed(): List<AudioDeviceInfo> {
    val connected = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList()
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return connected
    val types = audio.getAudioDevicesForAttributes(attributes).map { it.type }
    return connected.filter { it.type in types }
  }

  fun release() {
    hush()
    discard()
    answerWaiting()
  }

  private fun withEngine(use: () -> Unit) {
    if (ready) return use()
    waiting.add(use)
    if (engine != null) return
    var opening: TextToSpeech? = null
    opening = TextToSpeech(context) { status -> clock.post { opened(opening, status == TextToSpeech.SUCCESS) } }
    engine = opening
    clock.postDelayed({ opened(opening, false) }, ENGINE_WAIT_MS)
  }

  private fun opened(of: TextToSpeech?, usable: Boolean) {
    if (of == null || of !== engine || ready) return
    if (usable) {
      of.setOnUtteranceProgressListener(progress)
      of.setAudioAttributes(attributes)
      ready = true
    } else {
      discard()
    }
    answerWaiting()
  }

  private fun answerWaiting() {
    val asked = waiting.toList()
    waiting.clear()
    asked.forEach { it() }
  }

  private fun discard() {
    engine?.shutdown()
    engine = null
    ready = false
  }

  private fun begin(current: Turn, wanted: Locale) {
    val speaker = engine
    if (speaker == null || !choose(speaker, wanted)) return finish(current, Spoken.UNAVAILABLE)
    if (!takeFocus()) return finish(current, Spoken.FAILED)
    say(current)
  }

  private fun choose(speaker: TextToSpeech, wanted: Locale): Boolean {
    val known = speaker.setLanguage(wanted) >= TextToSpeech.LANG_AVAILABLE
    val offline = offlineVoices(speaker, wanted)
    val best = offline.firstOrNull { it == speaker.voice }
      ?: offline.maxWithOrNull(compareBy<Voice>({ it.locale.country == wanted.country }, { it.quality }))
    if (best != null && speaker.setVoice(best) == TextToSpeech.SUCCESS) return true
    return known
  }

  private fun offlineVoices(speaker: TextToSpeech, wanted: Locale): List<Voice> =
    try {
      speaker.voices.orEmpty().filter {
        it.locale.language == wanted.language &&
          !it.isNetworkConnectionRequired &&
          TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED !in it.features.orEmpty()
      }
    } catch (e: RuntimeException) {
      emptyList()
    }

  private fun say(current: Turn) {
    val speaker = engine ?: return finish(current, Spoken.FAILED)
    current.id = "said-${++count}"
    failUnlessWithin(START_WAIT_MS)
    if (speaker.speak(current.pieces[current.at], TextToSpeech.QUEUE_FLUSH, null, current.id) != TextToSpeech.SUCCESS) {
      discard()
      finish(current, Spoken.FAILED)
    }
  }

  private fun turnOf(id: String?): Turn? = turn?.takeIf { it.id == id }

  private fun started(id: String?) {
    val current = turnOf(id) ?: return
    failUnlessWithin(END_WAIT_MS + current.pieces[current.at].length * SLOWEST_CHARACTER_MS)
  }

  private fun failUnlessWithin(delay: Long) {
    clock.removeCallbacks(stalled)
    clock.postDelayed(stalled, delay)
  }

  private fun ended(id: String?) {
    val current = turnOf(id) ?: return
    clock.removeCallbacks(stalled)
    if (++current.at < current.pieces.size) say(current) else finish(current, Spoken.ENDED)
  }

  private fun failed(id: String?) {
    val current = turnOf(id) ?: return
    finish(current, Spoken.FAILED)
  }

  private fun stopped(id: String?) {
    val current = turnOf(id) ?: return
    finish(current, Spoken.ENDED)
  }

  private fun finish(current: Turn, outcome: Spoken) {
    if (turn !== current) return
    turn = null
    clock.removeCallbacks(stalled)
    giveFocusBack()
    current.done(outcome)
  }

  @Suppress("DEPRECATION")
  private fun takeFocus(): Boolean {
    val answer = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
        .setAudioAttributes(attributes)
        .setOnAudioFocusChangeListener(focusChanged)
        .build()
      focus = request
      audio.requestAudioFocus(request)
    } else {
      audio.requestAudioFocus(focusChanged, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
    }
    return answer == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
  }

  @Suppress("DEPRECATION")
  private fun giveFocusBack() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      focus?.let { audio.abandonAudioFocusRequest(it) }
      focus = null
    } else {
      audio.abandonAudioFocus(focusChanged)
    }
  }
}

private fun localeFor(asked: String?): Locale {
  val phone = Locale.getDefault()
  val wanted = asked?.takeIf { it == "fr" || it == "en" } ?: if (phone.language == "fr") "fr" else "en"
  if (phone.language == wanted) return phone
  return if (wanted == "fr") Locale.FRANCE else Locale.US
}

private fun pieces(text: String): List<String> {
  val most = TextToSpeech.getMaxSpeechInputLength()
  val pieces = mutableListOf<String>()
  var rest = text.trim()
  while (rest.length > most) {
    val cut = cutWithin(rest.substring(0, most))
    pieces.add(rest.substring(0, cut))
    rest = rest.substring(cut).trimStart()
  }
  if (rest.isNotEmpty()) pieces.add(rest)
  return pieces
}

private fun cutWithin(head: String): Int {
  val sentence = head.indexOfLast { it == '.' || it == '!' || it == '?' || it == '\n' }
  if (sentence > 0) return sentence + 1
  val space = head.indexOfLast { it.isWhitespace() }
  if (space > 0) return space
  return if (head.last().isHighSurrogate()) head.length - 1 else head.length
}
