package net.e_xode.drover

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.Locale

@InvokeArg
class DictationAsked {
  var language: String? = null
}

@TauriPlugin
class DictationPlugin(activity: Activity) : Plugin(activity) {
  @Command
  fun dictate(invoke: Invoke) {
    val asked = invoke.parseArgs(DictationAsked::class.java).language
    val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
      .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
      .putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1)
    tag(asked)?.let { intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, it) }
    try {
      startActivityForResult(invoke, intent, "heard")
    } catch (e: ActivityNotFoundException) {
      invoke.reject("no speech service", "unavailable")
    } catch (e: SecurityException) {
      invoke.reject("the speech service refused", "failed")
    }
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
          nothingHeard(invoke)
        } else {
          val answer = JSObject()
          answer.put("text", text)
          invoke.resolve(answer)
        }
      }
      RecognizerIntent.RESULT_NO_MATCH -> nothingHeard(invoke)
      Activity.RESULT_CANCELED -> invoke.resolve(JSObject())
      else -> invoke.reject("the speech service did not answer", "failed")
    }
  }

  private fun nothingHeard(invoke: Invoke) {
    invoke.reject("nothing was heard", "nothing")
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
