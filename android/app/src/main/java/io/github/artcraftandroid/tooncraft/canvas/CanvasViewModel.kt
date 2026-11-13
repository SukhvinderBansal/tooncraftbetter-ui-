package io.github.artcraftandroid.tooncraft.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import io.github.artcraftandroid.tooncraft.core.FileException
import io.github.artcraftandroid.tooncraft.core.Session
import java.io.File

/**
 * Keeps the core's session across configuration changes (turning the tablet, a new density), and
 * tells the interface when to read it again. The project open is kept in the app's own files:
 * opened when the app starts, saved whenever it goes to the background.
 */
class CanvasViewModel(app: Application) : AndroidViewModel(app) {
    /** The project open: the one kept from last time, or a new one. */
    val session: Session = Session()

    private val kept = File(app.filesDir, "projects/current.tsproj")

    init {
        if (kept.isFile) {
            try {
                session.openProject(kept.absolutePath)
            } catch (e: FileException) {
                Log.e("ToonCraft", "opening the kept project", e)
            }
        }
    }

    /** Saves the project open over the kept one, off the main thread. */
    fun save() {
        Thread {
            try {
                kept.parentFile?.mkdirs()
                session.saveProject(kept.absolutePath)
            } catch (e: FileException) {
                Log.e("ToonCraft", "saving the project", e)
            }
        }.start()
    }

    /** The bars hidden (the fullscreen button, or its shortcut). */
    var fullscreen by mutableStateOf(false)

    /** Moves on whenever the session may have changed: what the interface shows is read again. */
    var version by mutableIntStateOf(0)
        private set

    fun changed() {
        version++
    }

    override fun onCleared() {
        session.detachWindow()
        session.close()
    }
}
