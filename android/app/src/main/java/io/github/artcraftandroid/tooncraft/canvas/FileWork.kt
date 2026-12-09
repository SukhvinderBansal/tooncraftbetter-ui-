package io.github.artcraftandroid.tooncraft.canvas

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Work on the app's files (a project or folder duplicated or deleted, projects copied out to share)
 * one job at a time away from the screen's thread: [start]'s work runs on [run]'s thread (a big
 * project takes seconds to copy, and the screen never waits for it), and what came of it goes to its
 * `done` on [post]'s thread: what the work returned, or what went wrong. Whatever the work throws is
 * handed on, never the app taken down by a file.
 */
class FileWork(private val run: (Runnable) -> Unit, private val post: (Runnable) -> Unit) {
    /** A job is under way: another waits for it to end. */
    @Volatile
    var busy = false
        private set

    /** Starts [work]; false (nothing done) while another job is under way. */
    fun <T> start(work: () -> T, done: (T?, Exception?) -> Unit): Boolean {
        if (busy) return false
        busy = true
        run(
            Runnable {
                var result: T? = null
                val failed = try {
                    result = work()
                    null
                } catch (e: Exception) {
                    e
                }
                post(
                    Runnable {
                        busy = false
                        done(result, failed)
                    },
                )
            },
        )
        return true
    }

    companion object {
        /** Where a coroutine reads or writes files (Settings Info's sizes): the threads for blocking work, never the main one. */
        val dispatcher: CoroutineDispatcher = Dispatchers.IO

        /** [block] run on [dispatcher], the calling coroutine waiting for it. */
        suspend fun <T> off(block: () -> T): T = withContext(dispatcher) { block() }
    }
}
