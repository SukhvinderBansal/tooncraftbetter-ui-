package io.github.artcraftandroid.tooncraft

import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.Shortcut
import io.github.artcraftandroid.tooncraft.ui.EditorScreen
import io.github.artcraftandroid.tooncraft.ui.Look
import io.github.artcraftandroid.tooncraft.ui.ProjectsScreen

/**
 * The app's two screens, the projects and the editor: a thin Compose shell over the core's library
 * and session (crates/core, through UniFFI). What happens is the core's; this draws what it says
 * and hands it the input.
 */
class MainActivity : ComponentActivity() {
    private val vm: CanvasViewModel by viewModels()

    /** In front: the core's clock saves the project every 30 seconds (if it changed). */
    override fun onResume() {
        super.onResume()
        vm.resumeAutosave()
    }

    /**
     * No longer in front (the recent apps, another app, the screen off): the project is saved (the
     * system may end the app any time after) and the clock stops until the app is in front again.
     */
    override fun onPause() {
        super.onPause()
        vm.pauseAutosave()
        vm.save()
    }

    /** Going to the background saves anything changed since (nothing, as a rule). */
    override fun onStop() {
        super.onStop()
        vm.save()
    }

    /** A hardware keyboard's keys go to the core's shortcuts. */
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (vm.showingProjects || vm.exporting) return super.onKeyDown(keyCode, event)
        val name = when (keyCode) {
            in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z -> ('a' + (keyCode - KeyEvent.KEYCODE_A)).toString()
            in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> ('0' + (keyCode - KeyEvent.KEYCODE_0)).toString()
            KeyEvent.KEYCODE_COMMA -> ","
            KeyEvent.KEYCODE_PERIOD -> "."
            KeyEvent.KEYCODE_LEFT_BRACKET -> "["
            KeyEvent.KEYCODE_RIGHT_BRACKET -> "]"
            KeyEvent.KEYCODE_SPACE -> "space"
            KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_FORWARD_DEL -> "delete"
            KeyEvent.KEYCODE_ESCAPE -> "escape"
            KeyEvent.KEYCODE_DPAD_LEFT -> "left"
            KeyEvent.KEYCODE_DPAD_RIGHT -> "right"
            KeyEvent.KEYCODE_DPAD_UP -> "up"
            KeyEvent.KEYCODE_DPAD_DOWN -> "down"
            KeyEvent.KEYCODE_MINUS -> "-"
            KeyEvent.KEYCODE_EQUALS -> "="
            else -> return super.onKeyDown(keyCode, event)
        }
        if (event.repeatCount > 0) return true
        // over Settings, keys only go to a shortcut waiting for them
        if (vm.settingsTab != null && vm.session.settingsRecording() == null) return super.onKeyDown(keyCode, event)
        val recording = vm.session.settingsRecording() != null
        val shortcut = vm.session.key(name, event.isCtrlPressed || event.isMetaPressed, event.isShiftPressed, event.isAltPressed)
        if (shortcut == null) {
            // the keys recorded (or refused: the sheet shows why)
            if (recording) {
                vm.changed()
                return true
            }
            return super.onKeyDown(keyCode, event)
        }
        when (shortcut) {
            Shortcut.Fullscreen -> vm.fullscreen = !vm.fullscreen
            Shortcut.Settings -> vm.openSettings(toFill = false)
            Shortcut.Export -> vm.openExport()
            Shortcut.Library -> vm.openLibrary()
            // the editor's own: its panels, the colour picker, the menu on top
            Shortcut.ColourPicker, Shortcut.DrawingLayerList, Shortcut.Properties, Shortcut.CloseMenu -> vm.panelKey(shortcut)
            else -> {}
        }
        vm.changed()
        return true
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
        super.onCreate(savedInstanceState)
        Look.loadFonts(assets)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) window.isNavigationBarContrastEnforced = false
        hideSystemBars()
        val model = vm
        if (savedInstanceState == null) openShared(intent)
        // laid out left to right in every language: a right-to-left one would mirror the bars
        setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                if (model.showingProjects) ProjectsScreen(model) else EditorScreen(model)
            }
        }
    }

    /** Opened again with a file (the app was already running): it is taken in as at a start. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        openShared(intent)
    }

    /** A PSD another app opened with this one or shared to it, taken in and opened. */
    private fun openShared(intent: Intent?) {
        val uri: Uri = when (intent?.action) {
            Intent.ACTION_VIEW -> intent.data
            Intent.ACTION_SEND -> if (Build.VERSION.SDK_INT >= 33) {
                intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra(Intent.EXTRA_STREAM)
            }
            else -> null
        } ?: return
        vm.openShared(this, uri)
    }

    /** The canvas uses the whole screen; the system's bars come back with a swipe from the edge. */
    private fun hideSystemBars() {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }
}
