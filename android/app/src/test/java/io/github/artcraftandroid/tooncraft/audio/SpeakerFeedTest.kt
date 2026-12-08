package io.github.artcraftandroid.tooncraft.audio

import java.util.concurrent.Semaphore
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The speaker's feed makes nothing while the app is out of sight: before, it made 512 frames of
 * sound every 11.6 ms (the speaker's pace) for as long as a scene with sound stayed open, the app in
 * the background too, and the system ended the app for the processor it took there.
 *
 * The speaker here takes a buffer only when the test gives it room for one, as a real speaker takes
 * the next once it has played one, so what the feed makes is counted against what the speaker took,
 * whatever the machine's load: a speaker paced by sleeps of 2 ms, on a busy PC whose sleeps last
 * longer, took 21 buffers in 300 ms where the test wanted 30, and the test failed with the feed right.
 */
class SpeakerFeedTest {
    private class Speaker {
        val made = AtomicInteger()
        val pauses = AtomicInteger()
        val plays = AtomicInteger()
        val paused = AtomicBoolean(false)

        /** The buffers the speaker has room for: a write waits for one, as a full speaker's does. */
        val room = Semaphore(0)

        fun feed() = SpeakerFeed(
            render = { made.incrementAndGet(); ByteArray(2048) },
            write = { check(!paused.get()) { "written while paused" }; room.acquireUninterruptibly() },
            pause = { paused.set(true); pauses.incrementAndGet() },
            play = { paused.set(false); plays.incrementAndGet() },
        )
    }

    /** Whether [ready] comes true within 5 s (only a broken feed takes that long). */
    private fun waitFor(ready: () -> Boolean): Boolean {
        val until = System.nanoTime() + 5_000_000_000L
        while (System.nanoTime() < until) {
            if (ready()) return true
            Thread.sleep(1)
        }
        return ready()
    }

    @Test
    fun restingMakesNothingAndFeedsAgainWhenBackInFront() {
        val speaker = Speaker()
        val feed = speaker.feed()
        try {
            // in front: a buffer made for each the speaker takes, and the next waiting to go in
            speaker.room.release(40)
            assertTrue("it feeds the speaker in front (${speaker.made.get()})", waitFor { speaker.made.get() >= 41 })
            assertEquals("never more than the speaker took and the next", 41, speaker.made.get())
            // out of sight: the write under way ends as the speaker takes it, then the speaker pauses
            feed.rest(true)
            speaker.room.release(1)
            assertTrue("paused", waitFor { speaker.pauses.get() == 1 })
            val resting = speaker.made.get()
            // the speaker has room for 40 more, but nothing is made or written while resting
            speaker.room.release(40)
            Thread.sleep(300)
            println("buffers made: in front 41, out of sight ${speaker.made.get() - resting}")
            assertEquals("nothing made while resting", resting, speaker.made.get())
            assertEquals("nothing written while resting", 40, speaker.room.availablePermits())
            // back in front: played again, and fed as the speaker takes buffers
            feed.rest(false)
            assertTrue(
                "it feeds again back in front (${speaker.made.get() - resting})",
                waitFor { speaker.made.get() >= resting + 41 },
            )
            assertEquals("paused once", 1, speaker.pauses.get())
            assertEquals("played again once", 1, speaker.plays.get())
        } finally {
            speaker.room.release(1_000)
            feed.stop(500)
        }
    }

    @Test
    fun stoppingWhileRestingEndsTheThread() {
        val speaker = Speaker()
        val feed = speaker.feed()
        feed.rest(true)
        // the write under way taken, so the feed comes to rest
        speaker.room.release(1)
        assertTrue("paused", waitFor { speaker.pauses.get() == 1 })
        val started = System.nanoTime()
        feed.stop(500)
        val ms = (System.nanoTime() - started) / 1_000_000
        println("stopped while resting in $ms ms")
        assertTrue("stopped at once ($ms ms)", ms < 200)
        assertEquals("not played again", 0, speaker.plays.get())
    }
}
