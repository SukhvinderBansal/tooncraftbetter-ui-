package io.github.artcraftandroid.tooncraft.canvas

import java.util.Locale

/**
 * What the app does when the system says it is short of memory, by the level it says, and the line
 * the log keeps of what the app holds as the system counts it (a log sent after the system ended
 * the app then shows what it took and where).
 */
internal object MemoryTrim {
    /** From this level on (Running Low) the core lets go of what it keeps only to draw quicker. */
    const val LETS_GO = 10

    /** From this level on (the interface hidden, then the background) the app is out of sight. */
    const val OUT_OF_SIGHT = 20

    enum class What {
        /** Only said in the log. */
        Told,

        /** In front: what is kept only to draw quicker is let go of, at once. */
        InFront,

        /** Out of sight: the project saved if it changed, then all that can be made again let go of. */
        OutOfSight,
    }

    fun what(level: Int): What = when {
        level >= OUT_OF_SIGHT -> What.OutOfSight
        level >= LETS_GO -> What.InFront
        else -> What.Told
    }

    /**
     * The line: the system's summary of the app's memory ([stats], its numbers in KB under the names
     * `Debug.MemoryInfo.getMemoryStats` gives them; a part it doesn't give is left out) and the Java
     * heap's [javaUsed] of [javaMost] bytes.
     */
    fun line(level: Int, stats: Map<String, String>, javaUsed: Long, javaMost: Long): String {
        fun mb(name: String): Long? = stats[name]?.trim()?.toLongOrNull()?.let { it / 1024 }
        val parts = listOf(
            "native heap" to "summary.native-heap",
            "graphics" to "summary.graphics",
            "Java heap" to "summary.java-heap",
            "code" to "summary.code",
            "stacks" to "summary.stack",
            "other" to "summary.private-other",
            "system" to "summary.system",
            "swapped" to "summary.total-swap",
        ).mapNotNull { (said, name) -> mb(name)?.let { "$said $it MB" } }
        val all = mb("summary.total-pss")?.let { "$it MB in all" } ?: "its sum not told"
        val java = String.format(Locale.ROOT, "the Java heap holds %d of %d MB", javaUsed shr 20, javaMost shr 20)
        val told = if (parts.isEmpty()) "" else ": " + parts.joinToString(", ")
        return "after letting go (level $level) the system counts the app as $all$told; $java"
    }
}
