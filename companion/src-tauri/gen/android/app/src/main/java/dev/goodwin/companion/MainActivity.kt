package dev.goodwin.companion

import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var updater: CompanionUpdater? = null

  override fun onWebViewHistoryChanged(webView: WebView) {
    super.onWebViewHistoryChanged(webView)
    val page = Uri.parse(webView.url ?: return)
    if (page.host == "tauri.localhost" && page.path == "/" && webView.canGoBack()) {
      // Returning to profiles ends the previous device's navigation history.
      webView.clearHistory()
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    setTheme(R.style.Theme_goodwin_companion)
    val bars = SystemBarStyle.light(Color.TRANSPARENT, Color.BLACK)
    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    super.onCreate(savedInstanceState)
    if (!BuildConfig.DEBUG && Build.SUPPORTED_ABIS.contains("arm64-v8a")) {
      updater = CompanionUpdater(this)
    }

    val content = findViewById<View>(android.R.id.content)
    val safeArea = WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, windowInsets ->
      val insets = windowInsets.getInsets(safeArea)
      view.setPadding(insets.left, insets.top, insets.right, insets.bottom)
      // The WebView still needs keyboard insets, even though the container handles the safe area.
      WindowInsetsCompat.Builder(windowInsets)
        .setInsets(safeArea, Insets.NONE)
        .build()
    }
    ViewCompat.requestApplyInsets(content)
  }

  override fun onPostResume() {
    super.onPostResume()
    updater?.check()
  }
}
