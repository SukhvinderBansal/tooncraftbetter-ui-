package io.github.artcraftandroid.tooncraft.ui

import io.github.artcraftandroid.tooncraft.core.ImportPath
import org.junit.Assert.assertEquals
import org.junit.Test

class PickedForTest {
    @Test
    fun filesPickedGoToTheirCallOrWhenItIsGoneToTheImportAllTheSame() {
        val took = mutableListOf<String>()
        val orphan = { files: List<ImportPath> -> took += "orphan ${files.size}" }
        val files = listOf(ImportPath("a.png", "/tmp/a.png"), ImportPath("b.png", "/tmp/b.png"))
        val shown = PickedFor { orphan }
        shown.launched { took += "launcher ${it.size}" }
        shown.take()(files)
        // once: a second delivery has no launcher waiting
        shown.take()(files.take(1))
        // the screen made again while the picker was up (turned, or the app ended behind it): a new
        // keeper, nothing launched from it, and the files still come in
        PickedFor { orphan }.take()(files)
        assertEquals(listOf("launcher 2", "orphan 1", "orphan 2"), took)
    }
}
