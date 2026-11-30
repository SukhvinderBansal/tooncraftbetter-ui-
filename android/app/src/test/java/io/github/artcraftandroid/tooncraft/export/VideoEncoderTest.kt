package io.github.artcraftandroid.tooncraft.export

import io.github.artcraftandroid.tooncraft.core.EncoderAsk
import io.github.artcraftandroid.tooncraft.core.EncoderTry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class VideoEncoderTest {
    private fun tries(vararg names: String) = names.flatMap { n ->
        listOf(EncoderAsk.HIGH_PROFILE, EncoderAsk.PLAIN, EncoderAsk.BARE).map { EncoderTry(n, it, 9_953_280u) }
    }

    @Test
    fun theEncodersAreTriedInTurnUntilOneStartsAndWhyEachBeforeItDidntIsKept() {
        // the first encoder refuses every way of asking (as on the tester's device, where the
        // system picked none for 1920x1080), the second takes the plain profile
        val asked = mutableListOf<Pair<String, EncoderAsk>>()
        val started = firstThatStarts(tries("c2.vendor.avc.encoder", "c2.android.avc.encoder")) { t ->
            asked += t.name to t.ask
            if (t.name == "c2.vendor.avc.encoder" || t.ask == EncoderAsk.HIGH_PROFILE) throw IllegalStateException("configure failed")
            "codec ${t.name}"
        }
        assertEquals("codec c2.android.avc.encoder", started.value?.second)
        assertEquals(EncoderAsk.PLAIN, started.value?.first?.ask)
        assertEquals(5, asked.size)
        assertEquals(4, started.refused.size)
        assertEquals("c2.vendor.avc.encoder (HIGH_PROFILE): configure failed", started.refused.first())
    }

    @Test
    fun noEncoderStartingGivesNoneAndEveryReason() {
        val started = firstThatStarts(tries("a", "b")) { throw RuntimeException("refused") }
        assertNull(started.value)
        assertEquals(6, started.refused.size)
        assertEquals(firstThatStarts(emptyList<EncoderTry>()) { 1 }.refused, emptyList<String>())
    }
}
