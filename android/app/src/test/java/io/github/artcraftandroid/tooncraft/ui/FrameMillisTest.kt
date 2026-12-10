package io.github.artcraftandroid.tooncraft.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.ui.MotionDurationScale
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FrameMillisTest {
    /** A 60 Hz display's frames, one each time one is asked for. */
    private class Frames : MonotonicFrameClock {
        var now = 1_000_000_000L
        override suspend fun <R> withFrameNanos(onFrame: (frameTimeNanos: Long) -> R): R {
            now += 16_666_667L
            return onFrame(now)
        }
    }

    /** The system's animations off (battery saver, an animator duration scale of 0). */
    private val off = object : MotionDurationScale {
        override val scaleFactor = 0f
    }

    private class Enough : RuntimeException("enough frames")

    @Test
    fun theFramesClockRunsWhileTheSystemsAnimationsAreOff() = runBlocking {
        val seen = mutableListOf<Long>()
        try {
            withContext(Frames() + off) {
                eachFrameMillis {
                    seen += it
                    if (seen.size == 73) throw Enough()
                }
            }
        } catch (expected: Enough) {
        }
        // 1.2 s of frames, each a frame's time on from the one before
        assertEquals(0L, seen.first())
        assertEquals(1200L, seen.last())
        assertTrue(seen.zipWithNext().all { (a, b) -> b - a in 16L..17L })
    }

    /** Why the preview's dot stood still (#78): a Compose animation is at its end on its first frame. */
    @Test
    fun aComposeAnimationGoesStraightToItsEndWhileTheSystemsAnimationsAreOff() = runBlocking {
        val clock = Animatable(0f)
        val seen = mutableListOf<Float>()
        withContext(Frames() + off) {
            clock.animateTo(1f, tween(1200, easing = LinearEasing)) { seen += value }
        }
        assertTrue("$seen", seen.isNotEmpty() && seen.all { it == 1f })
    }
}
