package net.e_xode.drover

import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsCompat.Type

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    keepAboveKeyboard(findViewById(android.R.id.content))
  }

  private fun keepAboveKeyboard(content: View) {
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val keyboard = insets.getInsets(Type.ime()).bottom
      view.setPadding(0, 0, 0, keyboard)
      if (keyboard == 0) {
        insets
      } else {
        val bars = insets.getInsets(Type.systemBars())
        WindowInsetsCompat.Builder(insets)
          .setInsets(Type.ime(), Insets.NONE)
          .setInsets(Type.systemBars(), Insets.of(bars.left, bars.top, bars.right, 0))
          .build()
      }
    }
  }
}
