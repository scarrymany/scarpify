package com.scarpify.app

import android.app.Activity
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.view.View
import android.webkit.PermissionRequest
import android.webkit.WebChromeClient
import android.webkit.WebView
import androidx.core.view.WindowCompat
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

@InvokeArg
class ConfigureArgs { lateinit var channel: Channel }
@InvokeArg
class PrepareArgs { var title: String = ""; var artist: String = ""; var durationMs: Long? = null; var artwork: String? = null }
@InvokeArg
class SessionArgs { var liked: Boolean = false; var repeat: String = "off"; var shuffle: Boolean = false; var artwork: String? = null }
@InvokeArg
class ThemeArgs { var theme: String = "dark" }
@InvokeArg
class UpdateArgs { var kind: String = ""; var positionMs: Long = 0 }

@TauriPlugin
class PlaybackPlugin(private val activity: Activity): Plugin(activity) {
    override fun load(webView: WebView) {
        applyTheme(false)
        // Playback can start from a command that is no longer inside the original tap.
        webView.settings.mediaPlaybackRequiresUserGesture = false
        // Keep the previous client so a custom cover can still open the file chooser.
        webView.post {
            val previous = webView.webChromeClient
            webView.webChromeClient = object : WebChromeClient() {
                override fun onPermissionRequest(request: PermissionRequest) {
                    activity.runOnUiThread {
                        previous?.onPermissionRequest(request) ?: request.deny()
                    }
                }
                override fun onShowFileChooser(view: WebView?, callback: android.webkit.ValueCallback<Array<android.net.Uri>>?, params: WebChromeClient.FileChooserParams?): Boolean {
                    return previous?.onShowFileChooser(view, callback, params) ?: false
                }
            }
        }
        (activity as AppCompatActivity).onBackPressedDispatcher.addCallback(activity,
            object: OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    if (PlaybackService.channel == null) activity.moveTaskToBack(true)
                    else PlaybackService.control("back")
                }
            })
    }

    @Command
    fun configure(invoke: Invoke) {
        PlaybackService.channel = invoke.parseArgs(ConfigureArgs::class.java).channel
        invoke.resolve()
    }

    @Command
    fun prepare(invoke: Invoke) {
        val args = invoke.parseArgs(PrepareArgs::class.java)
        try {
            PlaybackService.prepare(activity, args.title, args.artist, args.durationMs ?: 0, args.artwork ?: "")
            invoke.resolve()
        } catch (error: Exception) { invoke.reject(error.message ?: "Unable to start Android media playback") }
    }

    @Command
    fun syncSession(invoke: Invoke) {
        val args = invoke.parseArgs(SessionArgs::class.java)
        PlaybackService.syncSession(args.liked, args.repeat, args.shuffle, args.artwork ?: "")
        invoke.resolve()
    }

    @Command
    fun update(invoke: Invoke) {
        val args = invoke.parseArgs(UpdateArgs::class.java)
        PlaybackService.update(args.kind, args.positionMs)
        invoke.resolve()
    }

    @Command
    fun resume(invoke: Invoke) {
        try {
            PlaybackService.resume(activity)
            invoke.resolve()
        } catch (error: Exception) { invoke.reject(error.message ?: "Audio focus unavailable") }
    }

    @Command
    fun setTheme(invoke: Invoke) {
        val light = invoke.parseArgs(ThemeArgs::class.java).theme == "light"
        applyTheme(light)
        invoke.resolve()
    }

    private fun applyTheme(light: Boolean) {
        val color = if (light) Color.rgb(233, 233, 236) else Color.rgb(12, 12, 14)
        activity.window.setBackgroundDrawable(ColorDrawable(color))
        activity.window.decorView.setBackgroundColor(color)
        activity.findViewById<View>(android.R.id.content).setBackgroundColor(color)
        val controller = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        controller.isAppearanceLightStatusBars = light
        controller.isAppearanceLightNavigationBars = light
    }

    @Command
    fun background(invoke: Invoke) { activity.moveTaskToBack(true); invoke.resolve() }
}
