package net.e_xode.drover

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.SpeechRecognizer

enum class Ending { HEARD, NOTHING, FAILED, DROPPED }

private const val ANSWER_WAIT_MS = 5_000L
private const val LONGEST_MS = 300_000L

class Recording(
  context: Context,
  private val intent: Intent,
  private val started: () -> Unit,
  private val ended: (Ending, String) -> Unit
) : RecognitionListener {
  private val recognizer = SpeechRecognizer.createSpeechRecognizer(context)
  private val clock = Handler(Looper.getMainLooper())
  private val said = mutableListOf<String>()
  private var partial = ""
  private var segmented = false
  private var stopping = false
  private var over = false
  var begun = false
    private set

  fun start() {
    recognizer.setRecognitionListener(this)
    clock.postDelayed({ settle(true) }, ANSWER_WAIT_MS)
    listen()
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

  fun giveWay() {
    if (begun) settle(false) else cancel()
  }

  private fun listen() {
    segmented = false
    partial = ""
    try {
      recognizer.startListening(intent)
    } catch (e: SecurityException) {
      settle(true)
    }
  }

  private fun begin() {
    if (over || begun) return
    begun = true
    clock.removeCallbacksAndMessages(null)
    clock.postDelayed({ stop() }, LONGEST_MS)
    started()
  }

  private fun keep(text: String) {
    if (text.isNotBlank()) said.add(text.trim())
    partial = ""
  }

  private fun settle(failed: Boolean) {
    if (over) return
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
    release()
    said.clear()
    partial = ""
    ended(ending, text)
  }

  private fun release() {
    try {
      recognizer.destroy()
    } catch (e: IllegalArgumentException) {
    }
  }

  private fun first(results: Bundle?): String =
    results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull().orEmpty()

  override fun onReadyForSpeech(params: Bundle?) {
    begin()
  }

  override fun onBeginningOfSpeech() {
    begin()
  }

  override fun onPartialResults(partialResults: Bundle?) {
    val text = first(partialResults)
    if (!over && text.isNotBlank()) partial = text
  }

  override fun onSegmentResults(segmentResults: Bundle) {
    if (over) return
    segmented = true
    keep(first(segmentResults).ifBlank { partial })
  }

  override fun onEndOfSegmentedSession() {
    settle(false)
  }

  override fun onResults(results: Bundle?) {
    if (over) return
    val heard = first(results).ifBlank { partial }
    if (!segmented) keep(heard)
    if (stopping || heard.isBlank()) settle(false) else listen()
  }

  override fun onError(error: Int) {
    val silence = error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
    settle(!silence)
  }

  override fun onRmsChanged(rmsdB: Float) {}
  override fun onBufferReceived(buffer: ByteArray?) {}
  override fun onEndOfSpeech() {}
  override fun onEvent(eventType: Int, params: Bundle?) {}
}
