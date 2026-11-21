package io.github.artcraftandroid.tooncraft.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.platform.LocalContext
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.ImportFile
import io.github.artcraftandroid.tooncraft.core.RowAddItem
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.imageAddText
import io.github.artcraftandroid.tooncraft.core.videoImportTypes
import io.github.artcraftandroid.tooncraft.core.videoRefusalText
import java.io.File

/**
 * Media on the editor: Add Layer's Video (the system's picker, the movie copied where the decoder
 * reads it), Image (the Import Image alert, then Photos or Files) and Image Sequence (several
 * pictures), and what went wrong. What any of it means is the core's.
 */
@Composable
fun MediaLayer(s: Session, vm: CanvasViewModel, w: Float, h: Float, adding: RowAddItem?, onDone: () -> Unit) {
    val context = LocalContext.current
    var message by remember { mutableStateOf<Pair<String, String>?>(null) }
    var imageAlert by remember { mutableStateOf(false) }
    val failed = { title: String, text: String -> message = title to text }
    val video = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        Thread {
            try {
                val name = displayName(context, uri)
                // the decoder reads files: the movie copied into the app's own passing files first
                val dir = File(context.cacheDir, "import").apply { mkdirs() }
                val copy = File(dir, "movie-" + System.nanoTime() + "." + name.substringAfterLast('.', "mov"))
                context.contentResolver.openInputStream(uri)?.use { i -> copy.outputStream().use { i.copyTo(it) } }
                val refusal = s.importVideo(name, copy.absolutePath)
                copy.delete()
                if (refusal != null) {
                    val text = videoRefusalText(refusal)
                    failed(text.getOrElse(0) { "" }, text.getOrElse(1) { "" })
                }
            } catch (e: Exception) {
                android.util.Log.e("ToonCraft", "importing a movie", e)
                failed("Import Failed", e.message ?: "")
            }
            vm.changed()
        }.start()
    }
    val takeImage = { uri: android.net.Uri? ->
        if (uri != null) {
            Thread {
                val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                if (bytes == null || !s.importImage(displayName(context, uri), bytes)) {
                    failed("Import Failed", "The picture couldn't be read.")
                }
                vm.changed()
            }.start()
        }
    }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { takeImage(it) }
    val file = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { takeImage(it) }
    val sequence = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        Thread {
            val files = uris.mapNotNull { uri ->
                context.contentResolver.openInputStream(uri)?.use { ImportFile(displayName(context, uri), it.readBytes()) }
            }
            if (s.importImageSequence(files) == 0u) failed("Import Failed", "No picture could be read.")
            vm.changed()
        }.start()
    }
    LaunchedEffect(adding) {
        when (adding) {
            RowAddItem.VIDEO -> video.launch(videoImportTypes().toTypedArray())
            RowAddItem.IMAGE -> imageAlert = true
            RowAddItem.IMAGE_SEQUENCE -> sequence.launch(arrayOf("image/*"))
            else -> {}
        }
        if (adding != null) onDone()
    }
    if (imageAlert) {
        val text = imageAddText()
        Alert(w, h, text.getOrElse(0) { "" }, "", text.drop(1).map { it to false }) { i ->
            imageAlert = false
            when (i) {
                0 -> photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                1 -> file.launch(arrayOf("image/*"))
            }
        }
    }
    message?.let { (title, text) -> Alert(w, h, title, text, listOf("OK" to false)) { message = null } }
}

/** A video row's one cell from [x0] to [x1] (pixels) at the row whose top is [y], [row] tall, [d]
 * pixels a dp: the cell's [ground] with a film's perforations ([glyph] at 40 %) along its edges every
 * 10 dp. */
fun DrawScope.videoCell(x0: Float, x1: Float, y: Float, row: Float, radius: Float, d: Float, ground: Color, glyph: Color) {
    drawRoundRect(ground, Offset(x0, y), Size(x1 - x0, row), CornerRadius(radius))
    val hole = glyph.copy(alpha = 0.4f)
    var x = x0 + 3 * d
    while (x + 4 * d < x1) {
        for (top in listOf(y + 3 * d, y + row - 7 * d)) {
            drawRoundRect(hole, Offset(x, top), Size(4 * d, 4 * d), CornerRadius(d))
        }
        x += 10 * d
    }
}
