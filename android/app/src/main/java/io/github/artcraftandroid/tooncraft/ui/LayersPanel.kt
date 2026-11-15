package io.github.artcraftandroid.tooncraft.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.DrawingLayerInfo
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.LayerAction
import io.github.artcraftandroid.tooncraft.core.LayerList
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.layerActionLabel
import io.github.artcraftandroid.tooncraft.core.rowMarkers
import java.nio.ByteBuffer

/** The layers' thumbnails as bitmaps, made again only when a layer changes. */
private class LayerThumbs {
    private val kept = HashMap<ULong, Pair<ULong, ImageBitmap>>()

    fun get(s: Session, index: Int, layer: DrawingLayerInfo, side: Int): ImageBitmap? {
        kept[layer.id]?.let { (version, image) -> if (version == layer.version) return image }
        val t = s.drawingLayerThumbnail(index.toUInt(), side.toUInt(), side.toUInt()) ?: return null
        val bitmap = Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.pixels))
        return bitmap.asImageBitmap().also { kept[layer.id] = layer.version to it }
    }
}

/**
 * The Layers panel: the current drawing's layers, docked beside the right bar from [top] to
 * [bottom] on a screen [w] wide, with its add menu, each layer's menu and renaming in place.
 */
@Composable
fun LayersPanel(s: Session, vm: CanvasViewModel, w: Float, top: Float, bottom: Float) {
    val t = Look.theme
    val z = Look.sizes
    val layers = remember(vm.version) { s.drawingLayers() }
    val thumbs = remember { LayerThumbs() }
    var addMenu by remember { mutableStateOf<Float?>(null) }
    var layerMenu by remember { mutableStateOf<Pair<Int, Float>?>(null) }
    var renaming by remember { mutableStateOf<Pair<Int, String>?>(null) }
    val left = w - z.sideBar - z.panelWidth

    Box(Modifier.offset(left.dp, top.dp).size(z.panelWidth.dp, (bottom - top).dp).background(rgb(t.background1)).blockTouches())
    At(left + 15.5f, top, 200f, z.panelHeader) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label("Drawing Layers", 20.5f, rgb(t.panelTitle), semibold = true) }
    }
    At(left + z.panelAddX, top, z.button, z.button) {
        IconButton(Icon.ADD, modifier = Modifier.fillMaxSize()) {
            addMenu = top + z.button / 2f
            layerMenu = null
        }
    }
    // the rows, where a drag puts them; a press held on one lifts it to drag it elsewhere (the eyes
    // and a name being typed take their own presses, over the list's)
    val listTop = top + z.panelHeader
    val drag = rememberListDrag(s, LayerList.DRAWING_LAYERS)
    val view = drag.view()
    val rowTop = { i: Int -> drag.top(view, i, i * z.panelRow) }
    val latestTops by rememberUpdatedState(List(layers.size) { rowTop(it) })
    val latestLayers by rememberUpdatedState(layers)
    val latestRenaming by rememberUpdatedState(renaming?.first)
    val latestBottom by rememberUpdatedState(bottom)
    val latestListTop by rememberUpdatedState(listTop)
    Box(
        Modifier.offset(left.dp, listTop.dp).size(z.panelWidth.dp, (bottom - listTop).coerceAtLeast(0f).dp).pointerInput(Unit) {
            listGestures(
                s,
                drag,
                z.panelWidth,
                visible = { latestBottom - latestListTop },
                pick = { _, y -> latestTops.indexOfFirst { y >= it && y < it + z.panelRow }.takeIf { it >= 0 && it != latestRenaming } },
                onChange = { vm.changed() },
            ) { i ->
                // a tap: the selected layer's menu, or another layer selected
                val layer = latestLayers.getOrNull(i) ?: return@listGestures
                if (layer.selected) {
                    layerMenu = i to (latestListTop + (latestTops.getOrNull(i) ?: 0f) + z.panelRow / 2f)
                    addMenu = null
                } else {
                    s.selectDrawingLayer(i.toUInt())
                }
                vm.changed()
            }
        },
    )
    layers.forEachIndexed { i, layer ->
        val y = listTop + rowTop(i)
        if (y + z.panelRow > bottom + 0.5f) return@forEachIndexed
        val held = view?.takeIf { it.index.toInt() == i }
        // its place stays empty while its picture is dragged
        if (held != null && !held.inPlace) return@forEachIndexed
        key(layer.id) {
            MovedRow(left, y, z.panelWidth, z.panelRow, held?.scale ?: 1f, 1f) {
                LayerRow(s, vm, i, layer, thumbs, live = held == null || held.scale == 1f, renaming = renaming, onRenamed = { renaming = null })
            }
        }
    }
    view?.preview?.let { p ->
        val layer = layers.getOrNull(view.index.toInt()) ?: return@let
        MovedRow(left + p.x - p.width / 2f, listTop + p.y - p.height / 2f, p.width, p.height, 1f, p.alpha) {
            LayerRow(s, vm, view.index.toInt(), layer, thumbs, live = false, renaming = null, onRenamed = {})
        }
    }

    addMenu?.let { y ->
        Menu(left, y, 160f, listOf(listOf(0 to "Layer", 1 to "Group")), onClose = { addMenu = null }) { item ->
            addMenu = null
            if (item == 0) {
                s.addDrawingLayer()
                vm.changed()
            }
        }
    }
    layerMenu?.let { (index, y) ->
        val layer = layers.getOrNull(index)
        if (layer == null) {
            layerMenu = null
            return@let
        }
        val groups = s.layerMenu(index.toUInt()).map { g -> g.map { it to layerActionLabel(it) } }
        Menu(left, y, z.menuWidth, groups, onClose = { layerMenu = null }) { action ->
            layerMenu = null
            if (action == LayerAction.RENAME) {
                renaming = index to layer.name
            } else {
                s.layerAction(index.toUInt(), action)
                vm.changed()
            }
        }
    }
}

/**
 * Layer [i]'s row, inside a box the row's size: its thumbnail, badge, name (a field while
 * [renaming] it), markers and eye; [live], its eye and field work (else it is the lifted row or its
 * picture).
 */
@Composable
private fun LayerRow(
    s: Session,
    vm: CanvasViewModel,
    i: Int,
    layer: DrawingLayerInfo,
    thumbs: LayerThumbs,
    live: Boolean,
    renaming: Pair<Int, String>?,
    onRenamed: () -> Unit,
) {
    val t = Look.theme
    val z = Look.sizes
    val under = rgb(if (layer.selected) t.rowSelected else t.row)
    Box(Modifier.fillMaxSize().background(under))
    // a masked layer: the mask's arrow first, the rest moved along
    val shift = if (layer.clipped) z.clipShift else 0f
    if (layer.clipped) ClipArrow(0f, 0f, z.panelRow)
    // the thumbnail over the checker
    At(z.layerThumbX + shift, z.layerThumbY, z.layerThumb, z.layerThumb) {
        Canvas(Modifier.fillMaxSize()) {
            checkerIn(0f, 0f, size.width, size.height)
            thumbs.get(s, i, layer, size.width.toInt())?.let { drawImage(it, dstOffset = IntOffset.Zero, dstSize = IntSize(size.width.toInt(), size.height.toInt())) }
        }
    }
    // the type badge: a pixel layer's dot grid, a vector layer's curve
    At(z.layerBadgeX + shift, (z.panelRow - z.layerBadge) / 2f, z.layerBadge, z.layerBadge) {
        Canvas(Modifier.fillMaxSize()) {
            drawCircle(rgb(t.badge))
            if (layer.vector) {
                drawIcon(Icon.BADGE_VECTOR, rgb(t.foreground), rgb(t.badge))
            } else {
                for (dy in -1..1) for (dx in -1..1) drawCircle(rgb(t.foreground), radius = 0.9f * density, center = center + Offset(dx * 3f * density, dy * 3f * density))
            }
        }
    }
    At(z.layerNameX + shift, 0f, 146f - shift, z.panelRow) {
        if (live && renaming != null && renaming.first == i) {
            val focus = remember { FocusRequester() }
            var text by remember { mutableStateOf(renaming.second) }
            BasicTextField(
                text,
                onValueChange = { text = it },
                singleLine = true,
                textStyle = TextStyle(color = rgb(t.foreground), fontSize = units(15f), fontFamily = Look.family),
                cursorBrush = SolidColor(rgb(t.accent1)),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = {
                    s.renameDrawingLayer(i.toUInt(), text)
                    onRenamed()
                    vm.changed()
                }),
                modifier = Modifier.fillMaxWidth().focusRequester(focus),
            )
            LaunchedEffect(Unit) { focus.requestFocus() }
        } else {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(layer.name, 15f, rgb(t.foreground)) }
        }
    }
    RowMarkers(0f, 0f, z.panelRow, layer.locked, layer.fillReference, z.layerEyeX, layer.visible, under)
    val eye = if (layer.visible) Icon.EYE else Icon.EYE_CLOSED
    At(z.layerEyeX, (z.panelRow - 38f) / 2f, 38f, 38f) {
        if (live) {
            IconButton(eye, modifier = Modifier.fillMaxSize()) {
                s.setDrawingLayerVisible(i.toUInt(), !layer.visible)
                vm.changed()
            }
        } else {
            Canvas(Modifier.fillMaxSize()) { drawIcon(eye, rgb(t.icon), under) }
        }
    }
}

/**
 * The arrow a row masked by the one under it shows at its left (a row [rowH] tall at [left], [top]):
 * the arrow's icon cut to its narrow column, in the foreground's colour faded.
 */
@Composable
fun ClipArrow(left: Float, top: Float, rowH: Float) {
    val z = Look.sizes
    val colour = rgb(Look.theme.foreground).copy(alpha = z.clipArrowAlpha)
    At(left + z.clipArrowX, top + (rowH - z.clipArrowHeight) / 2f, z.clipArrowWidth, z.clipArrowHeight) {
        Box(Modifier.fillMaxSize().clipToBounds(), contentAlignment = Alignment.Center) {
            Canvas(Modifier.requiredSize(z.clipArrowHeight.dp)) { drawIcon(Icon.CLIPPING_MASK, colour, colour) }
        }
    }
}

/** A 5-unit checker over the given box. */
fun androidx.compose.ui.graphics.drawscope.DrawScope.checkerIn(x: Float, y: Float, w: Float, h: Float) {
    val t = Look.theme
    val sq = 5 * density
    drawRect(rgb(t.checkerLight), Offset(x, y), androidx.compose.ui.geometry.Size(w, h))
    var j = 0
    while (j * sq < h) {
        var i = j % 2
        while (i * sq < w) {
            val cw = minOf(sq, w - i * sq)
            val ch = minOf(sq, h - j * sq)
            drawRect(rgb(t.checkerDark), Offset(x + i * sq, y + j * sq), androidx.compose.ui.geometry.Size(cw, ch))
            i += 2
        }
        j++
    }
}

/**
 * A menu card left of [panelLeft], its middle at [y] (kept on the screen), its arrow pointing right
 * at the panel; [groups] of items and their labels, separated by lines.
 */
@Composable
private fun <T> Menu(panelLeft: Float, y: Float, width: Float, groups: List<List<Pair<T, String>>>, onClose: () -> Unit, onPick: (T) -> Unit) {
    val t = Look.theme
    val z = Look.sizes
    val rows = groups.sumOf { it.size }
    val height = 2 * z.menuPad + rows * z.menuRow + (groups.size - 1).coerceAtLeast(0) * (2 * z.menuGap + 1)
    val top = (y - height / 2f).coerceAtLeast(10f)
    val left = panelLeft - 14f - width
    val source = remember { MutableInteractionSource() }
    Box(Modifier.fillMaxSize().clickable(interactionSource = source, indication = null, onClick = onClose))
    // the arrow
    At(left + width - 1f, top, 15f, height) {
        Canvas(Modifier.fillMaxSize()) {
            val u = density
            val ty = (y - top) * u
            drawPath(Path().apply {
                moveTo(0f, ty - 13 * u)
                lineTo(14 * u, ty)
                lineTo(0f, ty + 13 * u)
                close()
            }, rgb(t.background3))
        }
    }
    Column(Modifier.offset(left.dp, top.dp).size(width.dp, height.dp).popoverCard().blockTouches().padding(vertical = z.menuPad.dp)) {
        groups.forEachIndexed { g, items ->
            if (g > 0) Box(Modifier.padding(vertical = z.menuGap.dp).fillMaxWidth().height(1.dp).background(rgb(t.separator)))
            for ((item, text) in items) {
                Box(
                    Modifier.fillMaxWidth().height(z.menuRow.dp).clickable { onPick(item) }.padding(start = z.menuLabelX.dp),
                    contentAlignment = Alignment.CenterStart,
                ) { Label(text, 16.5f, rgb(t.menuLabel)) }
            }
        }
    }
}

/** A row's markers (a locked row's padlock, a fill reference's bucket) before its eye at [eyeX]; faded while it is hidden. */
@Composable
fun RowMarkers(left: Float, top: Float, rowH: Float, locked: Boolean, fillReference: Boolean, eyeX: Float, visible: Boolean, under: Color) {
    val colour = rgb(Look.theme.foreground).copy(alpha = if (visible) 1f else 0.4f)
    val side = Look.sizes.marker
    for (m in rowMarkers(locked, fillReference, eyeX)) {
        At(left + m.x, top + (rowH - side) / 2f, side, side) {
            Canvas(Modifier.fillMaxSize()) { drawIcon(m.icon, colour, under) }
        }
    }
}
