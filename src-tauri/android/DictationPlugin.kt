package net.e_xode.drover

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Build
import android.os.LocaleList
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.util.Base64
import android.view.WindowManager
import android.webkit.WebView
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
import java.io.File
import java.util.Locale
import kotlin.concurrent.thread

private const val MICROPHONE = "microphone"

private const val SILENT_ATTEMPTS = 2
private val FORMER_MODEL_FOLDERS = listOf("vosk-model-small-fr-0.22", "vosk-model-small-fr-0.22.part")

private var detectionFailed = false
private var silentInARow = 0

@InvokeArg
class DictationAsked {
  var language: String? = null
  var live: Channel? = null
  var silence: Int = 6
  var longest: Int = 300
  var silenceMs: Int = 1_500
}

@InvokeArg
class MicrophoneAsked {
  var live: Channel? = null
  var free: Boolean = false
  var watch: Boolean = false
  var cancelled: Boolean = false
}

@InvokeArg
class FreeLeft {
  var over: Boolean = false
}

@InvokeArg
class SpeechAsked {
  var text: String = ""
  var language: String? = null
}

@InvokeArg
class SoundAsked {
  var sound: String = ""
}

@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = MICROPHONE)])
class DictationPlugin(private val activity: Activity) : Plugin(activity) {
  private var recording: Recording? = null
  private var outcome: ((Invoke) -> Unit)? = null
  private var waiting: Invoke? = null
  private var windowDetects = false
  private var microphone: MicrophoneStream? = null
  private var microphoneWanted = false
  private var free: FreeListening? = null
  private var freeWanted = false
  private var freeOn = false
  private var freeStreamWanted = false
  private var watched: MicrophoneStream? = null
  private var voiceAwaited: Channel? = null
  private val callAudio by lazy { CommunicationAudio(activity.applicationContext) }
  private val speaking by lazy { Speaking(activity.applicationContext, callAudio, ::voiceBegan, ::voiceOver) }

  override fun load(webView: WebView) {
    super.load(webView)
    val folder = activity.noBackupFilesDir
    thread(name = "former-model") {
      FORMER_MODEL_FOLDERS.forEach { File(folder, it).deleteRecursively() }
    }
  }

  @Command
  fun dictate(invoke: Invoke) {
    speaking.hush()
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
    stopStream("stopped")
    stopDriver()
    recording?.giveWay()
    speaking.hush()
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

  @Command
  fun startMicrophone(invoke: Invoke) {
    stopStream("stopped")
    stopDriver()
    recording?.giveWay()
    microphoneWanted = true
    val asked = invoke.parseArgs(MicrophoneAsked::class.java)
    if (!asked.watch) speaking.hush()
    freeStreamWanted = asked.free && !asked.watch
    val permission = getPermissionState(MICROPHONE)
    when {
      permission == PermissionState.GRANTED -> stream(invoke)
      asked.watch -> invoke.reject("the microphone is not allowed", "denied")
      permission == PermissionState.PROMPT || permission == PermissionState.PROMPT_WITH_RATIONALE ->
        requestPermissionForAlias(MICROPHONE, invoke, "allowedMicrophone")
      else -> refuseMicrophone(invoke)
    }
  }

  @PermissionCallback
  private fun allowedMicrophone(invoke: Invoke) {
    when {
      getPermissionState(MICROPHONE) != PermissionState.GRANTED -> refuseMicrophone(invoke)
      microphoneWanted -> stream(invoke)
      else -> {
        invoke.resolve()
        tellEvent(invoke.parseArgs(MicrophoneAsked::class.java).live, "stopped")
      }
    }
  }

  @Command
  fun stopMicrophone(invoke: Invoke) {
    stopStream("stopped")
    invoke.resolve()
  }

  @Command
  fun startFree(invoke: Invoke) {
    stopStream("stopped")
    stopDriver()
    recording?.giveWay()
    speaking.hush()
    outcome = null
    freeStreamWanted = false
    if (!SpeechRecognizer.isRecognitionAvailable(activity)) return invoke.reject("no speech service", "unavailable")
    freeWanted = true
    when (getPermissionState(MICROPHONE)) {
      PermissionState.GRANTED -> listenFreely(invoke)
      PermissionState.PROMPT, PermissionState.PROMPT_WITH_RATIONALE ->
        requestPermissionForAlias(MICROPHONE, invoke, "allowedFree")
      else -> refuseMicrophone(invoke)
    }
  }

  @PermissionCallback
  private fun allowedFree(invoke: Invoke) {
    when {
      getPermissionState(MICROPHONE) != PermissionState.GRANTED -> refuseMicrophone(invoke)
      freeWanted -> listenFreely(invoke)
      else -> {
        invoke.resolve()
        tellEvent(invoke.parseArgs(DictationAsked::class.java).live, "stopped")
      }
    }
  }

  @Command
  fun stopFree(invoke: Invoke) {
    val done = invoke.parseArgs(FreeLeft::class.java).over
    stopDriver()
    if (done) {
      freeOn = false
      freeStreamWanted = false
    }
    holdScreen()
    invoke.resolve()
  }

  @Command
  fun speak(invoke: Invoke) {
    val asked = invoke.parseArgs(SpeechAsked::class.java)
    speaking.speak(asked.text, asked.language) { outcome ->
      when (outcome) {
        Spoken.ENDED -> invoke.resolve()
        Spoken.UNAVAILABLE -> invoke.reject("no voice for this language", "unavailable")
        Spoken.FAILED -> invoke.reject("the voice did not speak", "failed")
      }
    }
  }

  @Command
  fun playSound(invoke: Invoke) {
    val sound = try {
      Base64.decode(invoke.parseArgs(SoundAsked::class.java).sound, Base64.DEFAULT)
    } catch (e: IllegalArgumentException) {
      return invoke.reject("the sound could not be read", "failed")
    }
    speaking.play(sound) { outcome ->
      when (outcome) {
        Played.ENDED -> played(invoke, "ended")
        Played.STOPPED -> played(invoke, "stopped")
        Played.UNAVAILABLE -> played(invoke, "unavailable")
        Played.FAILED -> invoke.reject("the sound did not play", "failed")
      }
    }
  }

  @Command
  fun stopSpeaking(invoke: Invoke) {
    speaking.hush()
    invoke.resolve()
  }

  @Command
  fun voiceOutput(invoke: Invoke) {
    val output = speaking.output()
    invoke.resolve(JSObject().apply {
      put("kind", output.kind)
      put("cancels", output.cancels)
      put("name", output.name)
    })
  }

  @Command
  fun speechAvailable(invoke: Invoke) {
    speaking.available { invoke.resolve(JSObject().apply { put("available", it) }) }
  }

  override fun onPause(activity: AppCompatActivity) {
    freeOn = false
    free?.leave()
    recording?.leave()
    microphone?.stop("left")
    speaking.hush()
    callAudio.leave()
    holdScreen()
  }

  override fun onDestroy(activity: AppCompatActivity) {
    freeOn = false
    free?.leave()
    recording?.cancel()
    stopStream("left")
    speaking.release()
    callAudio.leave()
  }

  private fun refuseMicrophone(invoke: Invoke) {
    freeWanted = false
    freeStreamWanted = false
    invoke.reject("the microphone was refused", "denied")
  }

  private fun stopStream(reason: String) {
    microphoneWanted = false
    microphone?.stop(reason)
    if (watched != null) watchOver()
  }

  private fun watchOver() {
    watched = null
    voiceAwaited = null
    if (!speaking.sounding) callAudio.leave()
  }

  private fun voiceBegan() {
    voiceAwaited?.let { tellEvent(it, "voiced") }
    voiceAwaited = null
  }

  private fun voiceOver(readingOver: Boolean) {
    if (readingOver || watched == null) callAudio.leave()
  }

  private fun played(invoke: Invoke, outcome: String) {
    invoke.resolve(JSObject().apply { put("outcome", outcome) })
  }

  private fun stopDriver() {
    freeWanted = false
    free?.stop()
  }

  private fun listenFreely(invoke: Invoke) {
    val asked = invoke.parseArgs(DictationAsked::class.java)
    val live = asked.live
    val silenceMs = asked.silenceMs
    val judged: (Ending) -> Unit = { if (it != Ending.NOTHING) judge(it) }
    free?.stop()
    var own: FreeListening? = null
    val next = FreeListening({ started, soFar, done ->
      Recording(activity, listening(invoke, silenceMs), languagesFor(invoke), silenceMs.toLong(), judged, started, soFar, done, free = true)
    }, { listeningNow ->
      if (listeningNow) {
        invoke.resolve()
      } else {
        freeOn = false
        invoke.reject("the speech service did not answer", "failed")
      }
    }, { name, value ->
      live?.send(JSObject().apply { put(name, value) })
    }, {
      if (free === own) free = null
      holdScreen()
    })
    own = next
    free = next
    freeOn = true
    holdScreen()
    next.start()
  }

  private fun tellEvent(live: Channel?, event: String) {
    live?.send(JSObject().apply { put("event", event) })
  }

  private fun stream(invoke: Invoke) {
    var answered = false
    var own: MicrophoneStream? = null
    val asked = invoke.parseArgs(MicrophoneAsked::class.java)
    val live = asked.live
    if (freeStreamWanted) freeOn = true
    val onSpeakers = asked.watch && asked.cancelled
    if (onSpeakers && speaking.onOwnSpeaker()) callAudio.enter() else callAudio.leave()
    val next = MicrophoneStream({
      answered = true
      invoke.resolve()
    }, { pcm ->
      live?.send(JSObject().apply { put("pcm", pcm) })
    }, { ending ->
      if (microphone === own) microphone = null
      if (own != null && watched === own) watchOver()
      val unopened = !answered && ending == "microphone_unavailable"
      if (unopened && asked.free && !asked.watch) freeOn = false
      holdScreen()
      if (unopened) {
        invoke.reject("the microphone did not open", ending)
      } else {
        if (!answered) invoke.resolve()
        tellEvent(live, ending)
      }
    }, asked.free, asked.cancelled)
    own = next
    microphone = next
    watched = if (asked.watch) next else null
    voiceAwaited = if (onSpeakers) live else null
    holdScreen()
    next.start()
  }

  private fun holdScreen() {
    val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
    if (recording != null || microphone != null || freeOn) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
  }

  private fun record(invoke: Invoke) {
    var begun = false
    val asked = invoke.parseArgs(DictationAsked::class.java)
    val live = asked.live
    val silenceMs = asked.silence * 1_000
    val next = Recording(activity, listening(invoke, silenceMs), languagesFor(invoke), silenceMs.toLong(), ::judge, {
      begun = true
      activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      state(invoke, "recording")
    }, { soFar ->
      live?.send(JSObject().apply { put("text", soFar) })
    }, { ending, text ->
      recording = null
      holdScreen()
      if (begun) deliver(ending, text)
      else state(invoke, if (ending == Ending.DROPPED) "cancelled" else "sheet")
    }, longestMs = asked.longest * 1_000L)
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

  private fun listening(invoke: Invoke, silence: Int): Intent {
    val intent = freeForm(invoke).putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      intent
        .putExtra(RecognizerIntent.EXTRA_ENABLE_FORMATTING, RecognizerIntent.FORMATTING_OPTIMIZE_QUALITY)
        .putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, silence)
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
