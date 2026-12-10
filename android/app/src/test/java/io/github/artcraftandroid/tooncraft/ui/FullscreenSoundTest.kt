package io.github.artcraftandroid.tooncraft.ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The sound went quiet in fullscreen and came back as it was left: the speaker was composed with
 * the bars, after the editor's fullscreen branch returns, so hiding them stopped it. (The tests
 * run in the app's module folder.)
 */
class FullscreenSoundTest {
    private val ui = File("src/main/java/io/github/artcraftandroid/tooncraft/ui")

    /** The composables (by name) whose bodies open the speaker on the session. */
    private fun speakers(): List<String> = ui.walk().filter { it.isFile && it.extension == "kt" }.flatMap { file ->
        val text = file.readText()
        Regex("""\.soundOut\(\)""").findAll(text).map { call ->
            Regex("""fun (\w+)\(""").findAll(text.substring(0, call.range.first)).last().groupValues[1]
        }.toList()
    }.distinct().toList()

    @Test
    fun theSpeakerIsComposedInFullscreenToo() {
        val speakers = speakers()
        assertEquals("one composable opens the speaker", 1, speakers.size)
        val editor = File(ui, "EditorScreen.kt").readText()
        val fullscreen = editor.indexOf("return@BoxWithConstraints")
        assertTrue("the editor's fullscreen branch is found", fullscreen > 0)
        val composed = editor.indexOf("${speakers[0]}(")
        assertTrue("${speakers[0]} is composed in the editor", composed > 0)
        assertTrue("${speakers[0]} is composed before the fullscreen branch leaves the bars out", composed < fullscreen)
    }
}
