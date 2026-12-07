package io.github.artcraftandroid.tooncraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Test

class MemoryTrimTest {
    @Test
    fun outOfSightTheAppSavesAndLetsGoOfAllItCanMakeAgain() {
        // the levels the system says: 5, 10, 15 in front; 20 hidden; 40, 60, 80 in the background
        assertEquals(MemoryTrim.What.Told, MemoryTrim.what(5))
        assertEquals(MemoryTrim.What.InFront, MemoryTrim.what(10))
        assertEquals(MemoryTrim.What.InFront, MemoryTrim.what(15))
        assertEquals(MemoryTrim.What.OutOfSight, MemoryTrim.what(20))
        assertEquals(MemoryTrim.What.OutOfSight, MemoryTrim.what(40))
        assertEquals(MemoryTrim.What.OutOfSight, MemoryTrim.what(80))
    }

    @Test
    fun theLineSaysWhatTheSystemCountsInMegabytes() {
        val stats = mapOf(
            "summary.total-pss" to "421888",
            "summary.native-heap" to "256000",
            "summary.graphics" to "20480",
            "summary.java-heap" to "35840",
            "summary.code" to "61440",
            "summary.stack" to "2048",
            "summary.private-other" to "30720",
            "summary.system" to "15360",
            "summary.total-swap" to "102400",
        )
        assertEquals(
            "after letting go (level 40) the system counts the app as 412 MB in all: native heap 250 MB, graphics 20 MB, " +
                "Java heap 35 MB, code 60 MB, stacks 2 MB, other 30 MB, system 15 MB, swapped 100 MB; " +
                "the Java heap holds 30 of 512 MB",
            MemoryTrim.line(40, stats, 30L shl 20, 512L shl 20),
        )
        // a system that tells less: what it tells, and no more
        assertEquals(
            "after letting go (level 20) the system counts the app as its sum not told: graphics 3 MB; " +
                "the Java heap holds 1 of 256 MB",
            MemoryTrim.line(20, mapOf("summary.graphics" to "3072", "summary.code" to "?"), 1L shl 20, 256L shl 20),
        )
    }
}
