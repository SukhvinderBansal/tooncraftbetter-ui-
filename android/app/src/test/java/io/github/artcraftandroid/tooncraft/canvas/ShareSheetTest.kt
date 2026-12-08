package io.github.artcraftandroid.tooncraft.canvas

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * An export shared to the app itself came back in as a copy of the project (a duplicate among the
 * projects, in place of a movie in the gallery). (The tests run in the app's module folder.)
 */
class ShareSheetTest {
    @Test
    fun everyFileTheAppSharesOutGoesThroughASheetWithoutTheApp() {
        val sources = File("src/main/java").walk().filter { it.isFile && it.extension == "kt" }.toList()
        assertTrue("the app's sources are found", sources.size > 20)
        // a share sheet made anywhere else could offer the app to itself (the log is text, which the app never takes in)
        val elsewhere = sources.filter { "createChooser(" in it.readText() }.map { it.name }.sorted()
        assertEquals(listOf("LogShare.kt", "ShareSheet.kt"), elsewhere)
        // and the sheet leaves the app's own screen out
        val sheet = sources.single { it.name == "ShareSheet.kt" }.readText()
        assertTrue("EXTRA_EXCLUDE_COMPONENTS" in sheet && "MainActivity::class.java" in sheet)
        // the file provider the sheet's check names is the one the manifest declares
        val manifest = File("src/main/AndroidManifest.xml").readText()
        assertTrue("android:authorities=\"\${applicationId}.files\"" in manifest)
    }

    @Test
    fun aFileTheAppHandedOutIsKnownWhenItComesBack() {
        val app = "io.github.artcraftandroid.tooncraft"
        assertTrue(ShareSheet.handedOut("$app.files", app))
        // another app's files, or a files app's copy of the same export, are taken in as ever
        assertFalse(ShareSheet.handedOut("com.android.externalstorage.documents", app))
        assertFalse(ShareSheet.handedOut("com.google.android.apps.docs.storage", app))
        assertFalse(ShareSheet.handedOut("$app.debug.files", app))
        assertFalse(ShareSheet.handedOut(null, app))
    }
}
