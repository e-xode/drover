package net.e_xode.drover

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Build
import android.os.LocaleList
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.view.WindowManager
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.Locale

private const val MICROPHONE = "microphone"
private const val SILENCE_MS = 6_000

private const val SILENT_ATTEMPTS = 2

private var detectionFailed = false
private var silentInARow = 0

@InvokeArg
class DictationAsked {
  var language: String? = null
  var live: Channel? = null
}

@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = MICROPHONE)])
class DictationPlugin(private val activity: Activity) : Plugin(activity) {
  private var recording: Recording? = null
  private var outcome: ((Invoke) -> Unit)? = null
  private var waiting: Invoke? = null
  private var windowDetects = false

  @Command
  fun dictate(invoke: Invoke) {
    openWindow(invoke, languagesFor(invoke))
  }

  @ActivityCallback
  private fun heard(invoke: Invoke, result: ActivityResult) {
    when (result.resultCode) {
      Activity.RESULT_OK -> {
        val text = result.data
          ?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)
          ?.firstOrNull()
          ?.takeIf { it.isNotBlank() }
        if (text == null) {
          judgeWindow(Ending.NOTHING)
          nothingHeard(invoke)
        } else {
          judgeWindow(Ending.HEARD)
          val answer = JSObject()
          answer.put("text", text)
          invoke.resolve(answer)
        }
      }
      RecognizerIntent.RESULT_NO_MATCH -> {
        judgeWindow(Ending.NOTHING)
        nothingHeard(invoke)
      }
      Activity.RESULT_CANCELED -> invoke.resolve(JSObject())
      else -> if (windowDetects) openPlainWindow(invoke) else invoke.reject("the speech service did not answer", "failed")
    }
  }

  private fun openWindow(invoke: Invoke, languages: List<String>) {
    windowDetects = languages.isNotEmpty()
    val intent = freeForm(invoke).putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1).detecting(languages)
    try {
      startActivityForResult(invoke, intent, "heard")
    } catch (e: ActivityNotFoundException) {
      invoke.reject("no speech service", "unavailable")
    } catch (e: SecurityException) {
      if (windowDetects) openPlainWindow(invoke) else invoke.reject("the speech service refused", "failed")
    }
  }

  private fun openPlainWindow(invoke: Invoke) {
    judgeWindow(Ending.FAILED)
    openWindow(invoke, emptyList())
  }

  private fun judgeWindow(ending: Ending) {
    if (windowDetects) judge(ending)
  }

  private fun judge(ending: Ending) {
    when (ending) {
      Ending.HEARD -> silentInARow = 0
      Ending.NOTHING -> if (++silentInARow >= SILENT_ATTEMPTS) detectionFailed = true
      Ending.FAILED -> detectionFailed = true
      Ending.DROPPED -> {}
    }
  }

  @Command
  fun startRecording(invoke: Invoke) {
    recording?.giveWay()
    outcome = null
    if (!SpeechRecognizer.isRecognitionAvailable(activity)) return state(invoke, "sheet")
    when (getPermissionState(MICROPHONE)) {
      PermissionState.GRANTED -> record(invoke)
      PermissionState.PROMPT -> requestPermissionForAlias(MICROPHONE, invoke, "answered")
      else -> state(invoke, "sheet")
    }
  }

  @PermissionCallback
  private fun answered(invoke: Invoke) {
    if (getPermissionState(MICROPHONE) == PermissionState.GRANTED) record(invoke)
    else invoke.reject("the microphone was refused", "denied")
  }

  @Command
  fun recorded(invoke: Invoke) {
    val ready = outcome
    when {
      ready != null -> {
        outcome = null
        ready(invoke)
      }
      recording != null -> {
        waiting?.resolve(JSObject())
        waiting = invoke
      }
      else -> invoke.reject("no recording", "failed")
    }
  }

  @Command
  fun stopRecording(invoke: Invoke) {
    recording?.stop()
    invoke.resolve()
  }

  @Command
  fun cancelRecording(invoke: Invoke) {
    recording?.cancel()
    invoke.resolve()
  }

  override fun onPause(activity: AppCompatActivity) {
    recording?.leave()
  }

  override fun onDestroy(activity: AppCompatActivity) {
    recording?.cancel()
  }

  private fun record(invoke: Invoke) {
    var begun = false
    val live = invoke.parseArgs(DictationAsked::class.java).live
    val next = Recording(activity, listening(invoke), languagesFor(invoke), ::judge, {
      begun = true
      activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      state(invoke, "recording")
    }, { soFar ->
      live?.send(JSObject().apply { put("text", soFar) })
    }, { ending, text ->
      recording = null
      activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      if (begun) deliver(ending, text)
      else state(invoke, if (ending == Ending.DROPPED) "cancelled" else "sheet")
    })
    recording = next
    next.start()
  }

  private fun deliver(ending: Ending, text: String) {
    val answer: (Invoke) -> Unit = {
      when (ending) {
        Ending.HEARD -> it.resolve(JSObject().apply { put("text", text) })
        Ending.DROPPED -> it.resolve(JSObject())
        Ending.NOTHING -> nothingHeard(it)
        Ending.FAILED -> it.reject("the speech service did not answer", "failed")
      }
    }
    val asked = waiting
    waiting = null
    if (asked != null) answer(asked) else outcome = answer
  }

  private fun state(invoke: Invoke, name: String) {
    invoke.resolve(JSObject().apply { put("state", name) })
  }

  private fun freeForm(invoke: Invoke): Intent {
    val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
      .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
    tag(invoke.parseArgs(DictationAsked::class.java).language)?.let { intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, it) }
    return intent
  }

  private fun listening(invoke: Invoke): Intent {
    val intent = freeForm(invoke).putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      intent
        .putExtra(RecognizerIntent.EXTRA_ENABLE_FORMATTING, RecognizerIntent.FORMATTING_OPTIMIZE_QUALITY)
        .putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, SILENCE_MS)
        .putExtra(RecognizerIntent.EXTRA_SEGMENTED_SESSION, RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS)
    }
    return intent
  }

  private fun nothingHeard(invoke: Invoke) {
    invoke.reject("nothing was heard", "nothing")
  }

  private fun languagesFor(invoke: Invoke): List<String> =
    if (detectionFailed) emptyList() else spokenLanguages(invoke.parseArgs(DictationAsked::class.java).language)

  private fun spokenLanguages(asked: String?): List<String> {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || tag(asked) != null) return emptyList()
    val phone = LocaleList.getDefault()
    val locales = (0 until phone.size()).mapNotNull { phone.get(it) } + listOf(Locale.FRANCE, Locale.US)
    return locales.distinctBy { it.language }.map { it.stripExtensions().toLanguageTag() }
  }

  private fun tag(asked: String?): String? {
    val wanted = asked?.takeIf { it == "fr" || it == "en" } ?: return null
    val phone = Locale.getDefault()
    if (phone.language == wanted) {
      return phone.toLanguageTag()
    }
    return if (wanted == "fr") "fr-FR" else "en-US"
  }
}
