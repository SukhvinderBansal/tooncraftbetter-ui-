package io.github.artcraftandroid.tooncraft.canvas

import android.os.Process
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SaverThreadTest {
    @Test
    fun savesRunBelowTheScreenButOutOfTheBackgroundGroup() {
        assertTrue(SaverThread.PRIORITY > Process.THREAD_PRIORITY_DEFAULT)
        // the system moves a thread at the background priority or below into its background group
        assertTrue(SaverThread.PRIORITY < Process.THREAD_PRIORITY_BACKGROUND)
        assertEquals(9, SaverThread.PRIORITY)
    }
}
