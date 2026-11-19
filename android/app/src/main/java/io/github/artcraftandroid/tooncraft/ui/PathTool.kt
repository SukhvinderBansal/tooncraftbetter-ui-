package io.github.artcraftandroid.tooncraft.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.shapePopoverLooks
import io.github.artcraftandroid.tooncraft.core.shapePresetPicture
import io.github.artcraftandroid.tooncraft.core.shapePresets
import java.nio.ByteBuffer

private val shapes = shapePopoverLooks()

/** The presets' pictures as bitmaps, [side] pixels square. */
private fun presetBitmaps(side: Int): List<ImageBitmap> = shapePresets().map { p ->
    val t = shapePresetPicture(p, side.toUInt())
    val bitmap = Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888)
    bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.pixels))
    bitmap.asImageBitmap()
}

/**
 * Add Shape's popover beside the tool bar, its middle level with the path tool at [anchorY] (kept on the screen),
 * its arrow toward the tool: the title, then the presets two to a row; a tap puts one in and closes it.
 */
@Composable
fun AddShapePopover(s: Session, vm: CanvasViewModel, h: Float, anchorY: Float, onClose: () -> Unit) {
    val t = Look.theme
    val tipX = Look.sizes.sideBar + shapes.arrowGap
    val left = tipX + shapes.arrowDepth
    val top = (anchorY - shapes.height / 2f).coerceIn(10f, maxOf(10f, h - shapes.height - 10f))
    val side = with(LocalDensity.current) { shapes.icon.dp.toPx() }.toInt().coerceAtLeast(1)
    val pictures = remember(side) { presetBitmaps(side) }
    val presets = remember { shapePresets() }
    Scrim(onClose)
    Box(Modifier.offset(left.dp, top.dp).size(shapes.width.dp, shapes.height.dp).popoverCard().blockTouches())
    // the arrow toward the tool
    val ay = anchorY.coerceIn(top + 26f, top + shapes.height - 26f)
    val half = shapes.arrowHalf
    At(tipX, ay - half, shapes.arrowDepth + 1.5f, 2 * half) {
        Canvas(Modifier.fillMaxSize()) {
            val p = Path().apply {
                moveTo(size.width, 0f)
                lineTo(0f, size.height / 2)
                lineTo(size.width, size.height)
                close()
            }
            drawPath(p, rgb(t.background3))
            drawLine(rgb(t.popoverBorder), Offset(size.width - density, 0f), Offset(0f, size.height / 2), density)
            drawLine(rgb(t.popoverBorder), Offset(0f, size.height / 2), Offset(size.width - density, size.height), density)
        }
    }
    Box(
        Modifier.offset((left + shapes.titleX).dp, (top + shapes.titleY).dp).size((shapes.width - shapes.titleX).dp, shapes.titleHeight.dp),
        contentAlignment = Alignment.CenterStart,
    ) { Label(shapes.title, shapes.titleSize, rgb(t.foreground), semibold = true) }
    val tint = ColorFilter.tint(rgb(t.foreground).copy(alpha = shapes.iconAlpha))
    val columns = shapes.columns.toInt().coerceAtLeast(1)
    presets.forEachIndexed { i, preset ->
        val x = left + (i % columns) * shapes.cell
        val y = top + shapes.gridTop + (i / columns) * shapes.cell
        At(x, y, shapes.cell, shapes.cell) {
            Box(
                Modifier.fillMaxSize().clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {
                    s.addShape(preset)
                    vm.changed()
                    onClose()
                },
                contentAlignment = Alignment.Center,
            ) {
                pictures.getOrNull(i)?.let { Image(it, contentDescription = null, modifier = Modifier.size(shapes.icon.dp), colorFilter = tint) }
            }
        }
    }
}
