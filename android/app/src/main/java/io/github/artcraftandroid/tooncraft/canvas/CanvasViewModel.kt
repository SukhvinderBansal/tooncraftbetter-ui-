package io.github.artcraftandroid.tooncraft.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import io.github.artcraftandroid.tooncraft.core.Session

/**
 * Keeps the core's session across configuration changes (turning the tablet, a new density), and
 * tells the interface when to read it again.
 */
class CanvasViewModel : ViewModel() {
    /** The project open: a new one, as the app makes it. */
    val session: Session = Session()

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
