package net.e_xode.drover

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.annotation.RequiresApi
import java.util.Locale

enum class Ending { HEARD, NOTHING, FAILED, DROPPED }

private const val ANSWER_WAIT_MS = 5_000L
private const val LONGEST_MS = 300_000L
private const val ON_DEVICE_WAIT_MS = 1_000L
private const val NO_SPEECH_MS = 8_000L
private const val NOTHING_SAID_MS = 60_000L

internal fun Intent.detecting(languages: List<String>): Intent {
  if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || languages.isEmpty()) return this
  return Intent(this)
    .putExtra(RecognizerIntent.EXTRA_ENABLE_LANGUAGE_DETECTION, true)
    .putStringArrayListExtra(RecognizerIntent.EXTRA_LANGUAGE_DETECTION_ALLOWED_LANGUAGES, ArrayList(languages))
    .putExtra(RecognizerIntent.EXTRA_ENABLE_LANGUAGE_SWITCH, RecognizerIntent.LANGUAGE_SWITCH_HIGH_PRECISION)
    .putStringArrayListExtra(RecognizerIntent.EXTRA_LANGUAGE_SWITCH_ALLOWED_LANGUAGES, ArrayList(languages))
}

private fun primary(tag: String): String = Locale.forLanguageTag(tag).language

private fun installedAmong(wanted: List<String>, installed: List<String>): List<String> {
  val usable = wanted.mapNotNull { tag ->
    installed.find { it == tag } ?: installed.find { primary(it) == primary(tag) }
  }
  val coversFirst = usable.isNotEmpty() && primary(usable.first()) == primary(wanted.first())
  return if (coversFirst && usable.size > 1) usable else emptyList()
}

class Recording(
  private val context: Context,
  private val plain: Intent,
  private var languages: List<String>,
  private val quietMs: Long,
  private val judged: (Ending) -> Unit,
  private val started: () -> Unit,
  private val heardSoFar: (String) -> Unit,
  private val ended: (Ending, String) -> Unit,
  private val free: Boolean = false
) {
  private var recognizer: SpeechRecognizer = heardBy(SpeechRecognizer.createSpeechRecognizer(context))
  private val clock = Handler(Looper.getMainLooper())
  private val said = mutableListOf<String>()
  private var partial = ""
  private var partials = false
  private var told = ""
  private var asking = false
  private var segmented = false
  private var stopping = false
  private var spoke = false
  private var unfinished = false
  private var left = false
  private var over = false
  private val quiet = Runnable { if (spoke || said.isNotEmpty()) stop() else settle(false) }
  private val handsFree = quietMs > 0L
  var begun = false
    private set

  fun start() {
    if (
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
      languages.isNotEmpty() &&
      SpeechRecognizer.isOnDeviceRecognitionAvailable(context)
    ) {
      askOnDevice()
    } else {
      listenAnew()
    }
  }

  fun stop() {
    if (over || stopping) return
    stopping = true
    clock.removeCallbacksAndMessages(null)
    clock.postDelayed({ settle(true) }, ANSWER_WAIT_MS)
    recognizer.stopListening()
  }

  fun cancel() {
    finish(Ending.DROPPED, "")
  }

  fun leave() {
    left = true
    if (begun && !handsFree) stop() else cancel()
  }

  fun giveWay() {
    stopping = true
    if (begun) settle(false) else cancel()
  }

  @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
  private fun askOnDevice() {
    asking = true
    clock.postDelayed({ useOnDevice(emptyList()) }, ON_DEVICE_WAIT_MS)
    try {
      val onDevice = SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
      release()
      recognizer = heardBy(onDevice)
      onDevice.checkRecognitionSupport(plain.detecting(languages), context.mainExecutor, object : RecognitionSupportCallback {
        override fun onSupportResult(recognitionSupport: RecognitionSupport) {
          useOnDevice(installedAmong(languages, recognitionSupport.installedOnDeviceLanguages))
        }

        override fun onError(error: Int) {
          useOnDevice(emptyList())
        }
      })
    } catch (e: RuntimeException) {
      useOnDevice(emptyList())
    }
  }

  private fun useOnDevice(installed: List<String>) {
    if (!asking || over || stopping) return
    asking = false
    if (installed.isEmpty()) renew() else languages = installed
    listenAnew()
  }

  private fun renew() {
    release()
    recognizer = heardBy(SpeechRecognizer.createSpeechRecognizer(context))
  }

  private fun heardBy(next: SpeechRecognizer): SpeechRecognizer {
    next.setRecognitionListener(Ears(next))
    return next
  }

  private fun listenAnew() {
    if (!begun) {
      clock.removeCallbacksAndMessages(null)
      clock.postDelayed({ fail() }, ANSWER_WAIT_MS)
    }
    listen()
  }

  private fun listen() {
    segmented = false
    partial = ""
    try {
      recognizer.startListening(plain.detecting(languages))
    } catch (e: SecurityException) {
      fail()
    }
  }

  private fun fallBack(): Boolean {
    if (languages.isEmpty() || stopping || over) return false
    languages = emptyList()
    judged(Ending.FAILED)
    keep(partial)
    renew()
    listenAnew()
    return true
  }

  private fun fail() {
    if (handsFree && heardWords()) return settle(true)
    if (!fallBack()) settle(true)
  }

  private fun heardWords(): Boolean = said.isNotEmpty() || partial.isNotBlank()

  private fun cutShort(): Boolean = unfinished || partial.isNotBlank() || said.isEmpty()

  private fun begin() {
    if (over || begun) return
    begun = true
    clock.removeCallbacksAndMessages(null)
    clock.postDelayed({ if (handsFree && !free) finish(Ending.FAILED, "") else stop() }, LONGEST_MS)
    if (handsFree) clock.postDelayed({ if (!heardWords()) settle(false) }, NOTHING_SAID_MS)
    if (!free) awaitQuiet(NO_SPEECH_MS)
    started()
  }

  private fun awaitQuiet(wait: Long = quietMs) {
    if (quietMs == 0L || over || stopping) return
    clock.removeCallbacks(quiet)
    clock.postDelayed(quiet, wait)
  }

  private fun keep(text: String) {
    if (text.isNotBlank()) said.add(text.trim())
    partial = ""
    unfinished = false
  }

  private fun tell() {
    if (over || !partials) return
    val text = (said + partial.trim()).filter { it.isNotEmpty() }.joinToString(" ")
    if (text == told) return
    told = text
    heardSoFar(text)
  }

  private fun settle(failed: Boolean) {
    if (over) return
    if (failed && handsFree && cutShort()) return finish(Ending.FAILED, "")
    keep(partial)
    val text = said.joinToString(" ")
    val ending = when {
      text.isNotEmpty() -> Ending.HEARD
      failed -> Ending.FAILED
      else -> Ending.NOTHING
    }
    finish(ending, text)
  }

  private fun finish(ending: Ending, text: String) {
    if (over) return
    over = true
    clock.removeCallbacksAndMessages(null)
    if (languages.isNotEmpty() && tellsAboutDetection(ending)) judged(ending)
    release()
    said.clear()
    partial = ""
    ended(ending, text)
  }

  private fun tellsAboutDetection(ending: Ending): Boolean {
    val interrupted = left || (stopping && !spoke)
    return when (ending) {
      Ending.HEARD -> true
      Ending.NOTHING -> begun && !interrupted
      Ending.FAILED -> !interrupted
      Ending.DROPPED -> false
    }
  }

  private fun release() {
    try {
      recognizer.destroy()
    } catch (e: IllegalArgumentException) {
    }
  }

  private fun first(results: Bundle?): String =
    results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()

  private inner class Ears(private val of: SpeechRecognizer) : RecognitionListener {
    private val current: Boolean
      get() = !over && of === recognizer

    override fun onReadyForSpeech(params: Bundle?) {
      if (current) begin()
    }

    override fun onBeginningOfSpeech() {
      if (current) {
        spoke = true
        unfinished = true
        begin()
        clock.removeCallbacks(quiet)
      }
    }

    override fun onPartialResults(partialResults: Bundle?) {
      if (!current) return
      val text = first(partialResults)
      if (text.isNotBlank()) {
        spoke = true
        unfinished = true
        if (text != partial) awaitQuiet()
        partial = text
        partials = true
        tell()
      }
    }

    override fun onSegmentResults(segmentResults: Bundle) {
      if (!current) return
      segmented = true
      val text = first(segmentResults).ifBlank { partial }
      if (text.isNotBlank()) {
        spoke = true
        awaitQuiet()
      }
      keep(text)
      tell()
    }

    override fun onEndOfSegmentedSession() {
      if (current) settle(false)
    }

    override fun onResults(results: Bundle?) {
      if (!current) return
      val heard = first(results).ifBlank { partial }
      if (!segmented) keep(heard)
      unfinished = false
      tell()
      if (heard.isNotBlank()) awaitQuiet()
      if (stopping || heard.isBlank()) settle(false) else listen()
    }

    override fun onError(error: Int) {
      if (!current) return
      if (asking) return useOnDevice(emptyList())
      val silence = error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
      if (silence) settle(handsFree && !stopping && partial.isNotBlank()) else fail()
    }

    override fun onRmsChanged(rmsdB: Float) {}
    override fun onBufferReceived(buffer: ByteArray?) {}
    override fun onEndOfSpeech() {
      if (current) awaitQuiet(if (partials) quietMs else NO_SPEECH_MS)
    }
    override fun onEvent(eventType: Int, params: Bundle?) {}
  }
}
