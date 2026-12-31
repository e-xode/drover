package net.e_xode.drover

import android.app.Activity
import android.content.ClipboardManager
import android.content.Context
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@TauriPlugin
class ClipboardPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun read(invoke: Invoke) {
    val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    val first = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
    invoke.resolve(JSObject().apply { put("text", first?.text?.toString().orEmpty()) })
  }
}
