package io.github.artcraftandroid.tooncraft.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.provider.OpenableColumns
import android.util.Log
import androidx.core.content.FileProvider
import androidx.lifecycle.AndroidViewModel
import io.github.artcraftandroid.tooncraft.core.FileException
import io.github.artcraftandroid.tooncraft.core.ProjectLibrary
import io.github.artcraftandroid.tooncraft.core.ProjectConfig
import io.github.artcraftandroid.tooncraft.core.ProjectImport
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.SettingsTab
import io.github.artcraftandroid.tooncraft.ui.Look
import java.io.File
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Keeps the core's session and the projects' library across configuration changes (turning the
 * tablet, a new density), and tells the interface when to read them again. The projects live in
 * the app's own files (`projects/`, one file each): the one open when the app last went away opens
 * again; otherwise the app starts on the projects screen. The open project is saved when the core's
 * clock says (every 30 seconds while the app is in front and something changed), whenever the app
 * stops being in front, and when the editor goes back to the projects: always on one thread of its
 * own at background priority, one save after another, so drawing and playback never wait for one.
 */
class CanvasViewModel(app: Application) : AndroidViewModel(app) {
    /** The project open in the editor. */
    val session: Session = Session()

    /** The projects screen's library (the project file kept before it joins it). */
    val library: ProjectLibrary = ProjectLibrary(File(app.filesDir, "projects").absolutePath)

    /** The projects screen shows (else the editor). */
    var showingProjects by mutableStateOf(false)

    /** Something went wrong, to say on the projects screen. */
    var message by mutableStateOf<String?>(null)

    private val main = Handler(Looper.getMainLooper())

    /** The thread saves run on: one at a time, below the screen's threads. */
    private val saver: ExecutorService = Executors.newSingleThreadExecutor { job ->
        Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND)
            job.run()
        }, "tooncraft-save")
    }

    /** The clock's save waits on the saver (none is asked for again until it has run). */
    private val autosaveWaiting = AtomicBoolean(false)

    /** The app is in front: the clock's saves are looked at. */
    private var autosaving = false

    private val autosaveTick = object : Runnable {
        override fun run() {
            if (!autosaving) return
            val due = session.autosaveDue()
            if (due != null && due <= 0.0 && autosaveWaiting.compareAndSet(false, true)) {
                saver.execute {
                    try {
                        session.autosave()
                    } catch (e: FileException) {
                        Log.e(TAG, "saving the project", e)
                    } finally {
                        autosaveWaiting.set(false)
                    }
                }
            }
            // looked at every second at most: a save the core makes due at once (a scene opened) goes soon
            main.postDelayed(this, ((due ?: 1.0) * 1000.0).toLong().coerceIn(250L, 1_000L))
        }
    }

    /** The app came to the front: the clock's saves start being looked at. */
    fun resumeAutosave() {
        if (autosaving) return
        autosaving = true
        main.post(autosaveTick)
    }

    /** The app stopped being in front: no clock saves until it is again. */
    fun pauseAutosave() {
        autosaving = false
        main.removeCallbacks(autosaveTick)
    }

    /** The bars hidden (the fullscreen button, or its shortcut). */
    var fullscreen by mutableStateOf(false)

    /** The Settings sheet shows, on this tab (at the Fill card when [settingsToFill]). */
    var settingsTab by mutableStateOf<SettingsTab?>(null)
    var settingsToFill by mutableStateOf(false)

    /** Opens Settings: on the tab last shown, or (the fill tool's More) Tools at the Fill card. */
    fun openSettings(toFill: Boolean) {
        settingsToFill = toFill
        settingsTab = if (toFill) SettingsTab.TOOLS else session.settingsTab()
    }

    /** The Export page shows. */
    var exporting by mutableStateOf(false)

    /** The effect being renamed in place: the row's (or the drawing layer's) effects, its id. */
    var renamingEffect by mutableStateOf<Pair<Boolean, ULong>?>(null)

    /** The Library sheet shows. */
    var clipLibrary by mutableStateOf(false)
        private set

    /** Opens the Library sheet: on the tab it was left on, out of select mode, no search. */
    fun openLibrary() {
        session.openClipLibrary()
        clipLibrary = true
        changed()
    }

    fun closeLibrary() {
        clipLibrary = false
        changed()
    }

    /** Opens the Export page on the project as it is. */
    fun openExport() {
        session.exportOpen()
        exporting = true
        changed()
    }

    /** Runs [block] on the main thread, then reads the session again. */
    fun post(block: () -> Unit) {
        main.post {
            block()
            changed()
        }
    }

    /** Moves on whenever the session may have changed: what the interface shows is read again. */
    var version by mutableIntStateOf(0)
        private set

    fun changed() {
        version++
    }

    /** Moves on with each pointer move on the canvas: what follows a drag (the transform tool's gizmo) is read again. */
    var moves by mutableIntStateOf(0)
        private set

    fun moved() {
        moves++
    }

    init {
        // the brush library and the brushes each tool holds, kept in the app's files
        session.setBrushFolder(File(app.filesDir, "brushes").absolutePath)
        // the palettes, the recent colours and the colour picker's page, beside the brushes
        session.setPaletteFolder(File(app.filesDir, "palettes").absolutePath)
        // the settings the core keeps (the fill tool's among them)
        session.setSettingsFolder(File(app.filesDir, "settings").absolutePath)
        // the fonts text layers can name: those imported (kept in the app's Fonts folder), then the
        // system's, read off the main thread (only their names; text in them drawn again after)
        // the system's movie decoder, its movies written beside the app's other passing files
        session.setVideoDecoder(io.github.artcraftandroid.tooncraft.video.VideoServices(), File(app.cacheDir, "videos").absolutePath)
        // how much memory was free at the start (large movies count twice when short of it)
        val memory = android.app.ActivityManager.MemoryInfo()
        app.getSystemService(android.app.ActivityManager::class.java)?.getMemoryInfo(memory)
        if (memory.availMem > 0) session.setDeviceMemory(memory.availMem.toULong())
        session.setFontFolder(File(app.filesDir, "Fonts").absolutePath)
        // the reader's languages: which of the system's fallback fonts draws characters a font lacks
        session.setLanguages(android.os.LocaleList.getDefault().toLanguageTags().split(",").filter { it.isNotBlank() })
        Thread {
            if (session.useSystemFonts() > 0u) android.os.Handler(android.os.Looper.getMainLooper()).post { changed() }
        }.start()
        // the interface's colours: the theme those settings pick
        Look.follow(session)
        val last = library.reopen()
        showingProjects = last == null || !open(last)
    }

    /** Opens the project file at [path] in the editor; false (and why) if it can't be read. */
    fun open(path: String): Boolean = try {
        session.openProject(path)
        showingProjects = false
        changed()
        true
    } catch (e: FileException) {
        Log.e(TAG, "opening $path", e)
        message = "The project couldn't be opened: ${e.message}"
        changed()
        false
    }

    /** Back to the projects screen, once the project is saved and let go of. */
    fun toProjects() {
        saver.execute {
            try {
                session.closeProject()
                main.post {
                    library.closed()
                    showingProjects = true
                    changed()
                }
            } catch (e: FileException) {
                // never left with changes that couldn't be saved: the editor stays
                Log.e(TAG, "saving the project", e)
            }
        }
    }

    /** Saves the project open back to its file (if it changed), on the saver's thread. */
    fun save() {
        saver.execute {
            try {
                session.save()
            } catch (e: FileException) {
                Log.e(TAG, "saving the project", e)
            }
        }
    }

    /** Create in the New Project sheet: the project made and opened. */
    fun create(config: ProjectConfig) {
        try {
            open(library.create(config))
        } catch (e: FileException) {
            message = "The project couldn't be made: ${e.message}"
            changed()
        }
    }

    /** A new folder, named "Unnamed"; its id, to rename it at once. */
    fun addFolder(): String? = try {
        library.addFolder().also { changed() }
    } catch (e: FileException) {
        message = "The folder couldn't be made: ${e.message}"
        changed()
        null
    }

    fun rename(id: String, name: String) {
        try {
            library.rename(id, name)
        } catch (e: FileException) {
            message = "It couldn't be renamed: ${e.message}"
        }
        library.setSelecting(false)
        changed()
    }

    fun duplicateSelected() {
        try {
            library.duplicateSelected()
        } catch (e: FileException) {
            message = "Not everything could be duplicated: ${e.message}"
        }
        changed()
    }

    /** The delete alert's Delete: the items it named go for good. */
    fun deleteItems(ids: List<String>) {
        try {
            library.deleteItems(ids)
        } catch (e: FileException) {
            message = "Not everything could be deleted: ${e.message}"
        }
        changed()
    }

    /**
     * Import: the files the system's picker gave, each taken in as the core says (projects into the
     * open folder, brushes and fonts to the app's own, a PSD a new project at the top, opened when
     * it was the only file); the first that couldn't be is told, and any note.
     */
    fun importFiles(context: Context, uris: List<Uri>) {
        if (uris.isEmpty()) return
        val resolver = context.contentResolver
        val picked = uris.size.toUInt()
        Thread {
            for (uri in uris) {
                val name = displayName(context, uri)
                try {
                    val bytes = resolver.openInputStream(uri)?.use { it.readBytes() } ?: error("no data")
                    val made = library.importFile(session, name, bytes, picked)
                    main.post { imported(made) }
                } catch (e: Exception) {
                    Log.e(TAG, "importing $name", e)
                    main.post { if (message == null) message = "$name couldn't be imported: ${e.message}" }
                }
            }
            main.post { changed() }
        }.start()
    }

    /**
     * A file another app opened with this one or shared to it (a PSD): taken in as the projects
     * screen's Import takes one picked file, the editor's project saved and let go of first, and
     * the PSD's new project opened.
     */
    fun openShared(context: Context, uri: Uri) {
        val resolver = context.contentResolver
        val name = displayName(context, uri)
        val editing = !showingProjects
        saver.execute {
            try {
                if (editing) session.closeProject()
                val bytes = resolver.openInputStream(uri)?.use { it.readBytes() } ?: error("no data")
                val made = library.importFile(session, name, bytes, 1u)
                main.post {
                    if (editing) {
                        library.closed()
                        showingProjects = true
                    }
                    imported(made)
                    changed()
                }
            } catch (e: Exception) {
                Log.e(TAG, "opening $name from another app", e)
                main.post {
                    message = "$name couldn't be imported: ${e.message}"
                    changed()
                }
            }
        }
    }

    /** What an import made: a PSD's note told, its project opened when the core says. */
    private fun imported(made: ProjectImport) {
        if (made !is ProjectImport.Psd) return
        made.note?.let { if (message == null) message = it }
        made.path?.let { open(it) }
    }

    /** The name a picked or shared file goes by. */
    private fun displayName(context: Context, uri: Uri): String =
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        } ?: uri.lastPathSegment ?: uri.toString()

    /** Export: the checked projects handed to the system's share sheet. */
    fun exportSelected(context: Context) {
        val files = library.exportSelected()
        changed()
        if (files.isEmpty()) return
        val dir = File(context.cacheDir, "export").apply {
            deleteRecursively()
            mkdirs()
        }
        val uris = ArrayList<Uri>()
        for (f in files) {
            val copy = File(dir, f.fileName)
            try {
                File(f.path).copyTo(copy, overwrite = true)
                uris.add(FileProvider.getUriForFile(context, context.packageName + ".files", copy))
            } catch (e: Exception) {
                Log.e(TAG, "exporting ${f.path}", e)
                message = "${f.fileName} couldn't be exported: ${e.message}"
            }
        }
        if (uris.isEmpty()) return
        val send = if (uris.size == 1) {
            Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0])
        } else {
            Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
        }
        send.type = "application/octet-stream"
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        context.startActivity(Intent.createChooser(send, null))
    }

    override fun onCleared() {
        pauseAutosave()
        saver.shutdown()
        session.detachWindow()
        session.close()
        library.close()
    }

    private companion object {
        const val TAG = "ToonCraft"
    }
}
