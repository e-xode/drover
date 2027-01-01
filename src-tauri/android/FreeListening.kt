package net.e_xode.drover

import android.os.Handler
import android.os.Looper
import android.os.SystemClock

private const val SHORT_NOTHING_MS = 1_000L
private const val SHORT_NOTHING_PAUSE_MS = 250L
private const val MOST_SHORT_NOTHINGS = 20
private const val FAILED_PAUSE_MS = 1_000L
private const val MOST_FAILURES = 2
private const val FAILURE = "dictation_failed"

class FreeListening(
  private val recorder: (() -> Unit, (String) -> Unit, (Ending, String) -> Unit) -> Recording,
  private val answer: (Boolean) -> Unit,
  private val tell: (String, String) -> Unit,
  private val closed: () -> Unit
) {
  private val clock = Handler(Looper.getMainLooper())
  private var recording: Recording? = null
  private var failures = 0
  private var shortNothings = 0
  private var answered = false
  private var over = false

  fun start() {
    listen()
  }

  fun stop() {
    end("stopped")
  }

  fun leave() {
    end("left")
  }

  private fun listen() {
    if (over) return
    val since = SystemClock.elapsedRealtime()
    val next = recorder(
      { answerOnce(true) },
      { soFar -> if (!over) tell("text", soFar) },
      { ending, text -> after(ending, text, SystemClock.elapsedRealtime() - since) }
    )
    recording = next
    next.start()
  }

  private fun after(ending: Ending, text: String, lasted: Long) {
    recording = null
    if (over) return
    when (ending) {
      Ending.HEARD -> {
        failures = 0
        shortNothings = 0
        tell("sentence", text)
        again(0L)
      }
      Ending.NOTHING -> nothing(lasted)
      Ending.FAILED -> failed()
      Ending.DROPPED -> {}
    }
  }

  private fun nothing(lasted: Long) {
    if (lasted >= SHORT_NOTHING_MS) {
      failures = 0
      shortNothings = 0
      again(0L)
    } else if (++shortNothings >= MOST_SHORT_NOTHINGS) {
      failed()
    } else {
      again(SHORT_NOTHING_PAUSE_MS)
    }
  }

  private fun failed() {
    shortNothings = 0
    if (++failures >= MOST_FAILURES) {
      end(FAILURE)
    } else {
      tell("failed", FAILURE)
      again(FAILED_PAUSE_MS)
    }
  }

  private fun again(pause: Long) {
    clock.postDelayed({ listen() }, pause)
  }

  private fun answerOnce(listening: Boolean) {
    if (answered) return
    answered = true
    answer(listening)
  }

  private fun end(reason: String) {
    if (over) return
    over = true
    clock.removeCallbacksAndMessages(null)
    recording?.cancel()
    recording = null
    if (reason == FAILURE && !answered) {
      answerOnce(false)
    } else {
      answerOnce(true)
      tell("ended", reason)
    }
    closed()
  }
}
