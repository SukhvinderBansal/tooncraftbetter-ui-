package io.github.artcraftandroid.tooncraft.ui

import androidx.compose.runtime.withFrameNanos

/**
 * Hands [onFrame] the milliseconds since the first frame, every frame, by the frames' own clock: what it
 * moves keeps moving while the system's animations are off (battery saver, an animator duration scale of
 * 0), where a Compose animation goes straight to its end and stays there.
 */
suspend fun eachFrameMillis(onFrame: (Long) -> Unit): Nothing {
    var start: Long? = null
    while (true) {
        withFrameNanos { now ->
            val first = start ?: now.also { start = it }
            onFrame((now - first) / 1_000_000)
        }
    }
}
