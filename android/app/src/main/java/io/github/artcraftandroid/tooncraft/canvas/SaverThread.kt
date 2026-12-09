package io.github.artcraftandroid.tooncraft.canvas

import android.os.Process

/**
 * The thread the open project's saves run on. Its priority is below the screen's threads, so
 * drawing and playback come first, but it is the most favourable that stays out of the system's
 * background group: a thread at [Process.THREAD_PRIORITY_BACKGROUND] or below is moved into it,
 * where an app in front gets a few percent of a small core for it. There the clock's saves of a
 * 10 MB project took 35 to 45 seconds each on a phone, one after the other, and an app that
 * crashed or was ended lost all the work since the last one that had finished.
 */
internal object SaverThread {
    const val PRIORITY = Process.THREAD_PRIORITY_BACKGROUND + Process.THREAD_PRIORITY_MORE_FAVORABLE
}
