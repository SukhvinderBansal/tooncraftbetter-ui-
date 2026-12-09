package io.github.artcraftandroid.tooncraft.canvas

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class FileWorkTest {
    /** Runnables kept to run when the test says, as the files' thread's and the main thread's queues. */
    private class Queue {
        val jobs = ArrayDeque<Runnable>()
        fun add(r: Runnable) {
            jobs.addLast(r)
        }
        fun runAll() {
            while (jobs.isNotEmpty()) jobs.removeFirst().run()
        }
    }

    @Test
    fun aDuplicateRunsOffTheScreensThreadAndWhatCameOfItIsToldOnIt() {
        val (files, screen) = Queue() to Queue()
        val work = FileWork(files::add, screen::add)
        val copied = mutableListOf<String>()
        var told: Pair<String?, Exception?>? = null
        assertTrue(work.start({ copied += "Walk"; "Walk Copy" }) { r, e -> told = r to e })
        // nothing copied on the calling (screen's) thread
        assertEquals(emptyList<String>(), copied)
        assertTrue(work.busy)
        files.runAll()
        assertEquals(listOf("Walk"), copied)
        // what came of it waits for the screen's thread
        assertNull(told)
        assertTrue(work.busy)
        screen.runAll()
        assertEquals("Walk Copy" to null, told)
        assertFalse(work.busy)
    }

    @Test
    fun aJobThatThrowsIsHandedOnNeverThrownAndASecondWaitsForTheFirst() {
        val (files, screen) = Queue() to Queue()
        val work = FileWork(files::add, screen::add)
        // the core's fault (a panic comes over as a runtime exception), not only a file error
        val fault = IllegalStateException("the core failed")
        var told: Exception? = null
        assertTrue(work.start<Unit>({ throw fault }) { _, e -> told = e })
        // a second tap (Delete while Duplicate runs): nothing
        assertFalse(work.start({ throw AssertionError("not run") }) { _, _ -> })
        files.runAll()
        screen.runAll()
        assertSame(fault, told)
        assertFalse(work.busy)
        // over: the next one runs
        var again = false
        assertTrue(work.start({ 3 }) { r, e -> again = r == 3 && e == null })
        files.runAll()
        screen.runAll()
        assertTrue(again)
    }

    @Test
    fun infosSizesAreReadOnTheThreadsForBlockingWorkNeverTheCallers() {
        assertSame(Dispatchers.IO, FileWork.dispatcher)
        runBlocking {
            val caller = Thread.currentThread()
            val reader = FileWork.off { Thread.currentThread() }
            assertNotSame(caller, reader)
        }
    }
}
