package io.github.artcraftandroid.tooncraft.canvas

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import io.github.artcraftandroid.tooncraft.core.Session

/** Keeps the core's session across configuration changes (turning the tablet, a new density). */
class CanvasViewModel(app: Application) : AndroidViewModel(app) {
    /** The artwork open: a new artwork's canvas is the screen's size. */
    val session: Session = app.resources.displayMetrics.let { Session(it.widthPixels.toUInt(), it.heightPixels.toUInt()) }

    override fun onCleared() {
        session.close()
    }
}
