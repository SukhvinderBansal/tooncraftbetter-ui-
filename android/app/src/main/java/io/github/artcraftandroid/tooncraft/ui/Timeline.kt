package io.github.artcraftandroid.tooncraft.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.focus.focusRequester
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.CellInfo
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.KeyRowInfo
import io.github.artcraftandroid.tooncraft.core.LayerList
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.TimelineInfo
import io.github.artcraftandroid.tooncraft.core.cellWidth
import io.github.artcraftandroid.tooncraft.core.frameAt
import io.github.artcraftandroid.tooncraft.core.frameX
import io.github.artcraftandroid.tooncraft.core.headerLayoutFx
import io.github.artcraftandroid.tooncraft.core.listIndent
import java.nio.ByteBuffer

/** The drawings' thumbnails as bitmaps, made again only when a drawing (or the size) changes. */
private class Thumbs {
    private val kept = HashMap<ULong, Triple<ULong, IntSize, ImageBitmap>>()

    fun get(s: Session, row: Int, cell: CellInfo, size: IntSize): ImageBitmap? {
        kept[cell.id]?.let { (version, at, image) -> if (version == cell.version && at == size) return image }
        val t = s.thumbnail(row.toUInt(), cell.id, size.width.toUInt(), size.height.toUInt()) ?: return null
        // the core's pixels are premultiplied RGBA, as a bitmap keeps them
        val bitmap = Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.pixels))
        val image = bitmap.asImageBitmap()
        kept[cell.id] = Triple(cell.version, size, image)
        return image
    }
}

/**
 * The timeline: the header with the transport, and when expanded the frame ruler, the rows (the
 * layer column and the drawings' cells) and the bottom bar.
 */
@Composable
fun Timeline(
    s: Session,
    vm: CanvasViewModel,
    w: Float,
    top: Float,
    height: Float,
    tl: TimelineInfo,
    renamingRow: Pair<Int, String>?,
    onRenamed: () -> Unit,
    onFps: () -> Unit,
    onSettings: (Popover, Float, Float) -> Unit,
    onRowMenu: (Int, Float, Float) -> Unit,
) {
    val t = Look.theme
    val z = Look.sizes
    Box(Modifier.offset(0.dp, top.dp).size(w.dp, height.dp).background(rgb(t.background2)).blockTouches())
    Header(s, vm, w, top, tl, onFps, onSettings)
    if (!tl.expanded) return
    val rulerTop = top + z.timelineHeader
    val rowsTop = rulerTop + z.timelineRuler
    val bottomTop = top + height - z.timelineBottom
    var scroll by remember { mutableFloatStateOf(0f) }
    val thumbs = remember { Thumbs() }
    val measurer = rememberTextMeasurer()
    val frameWidth = z.frameWidth
    val latest by rememberUpdatedState(tl)
    val rowCount = tl.rows.size + 1
    // keyframe mode: the selected row's property rows under it, pushing the rows below down
    val keys = remember(vm.version, tl.keyframeMode) { if (tl.keyframeMode) s.keyRows() else emptyList() }
    val latestKeys by rememberUpdatedState(keys)
    val selRow = tl.rows.indexOfFirst { it.selected }
    val below = keys.size * z.keyRow
    val rowTop = { i: Int -> i * z.timelineRow + if (selRow in 0 until i) below else 0f }

    // the layer column: the rows' headers where a drag puts them; a press held on one lifts it to
    // drag it elsewhere (the eyes, a name being typed and the property labels take their own presses,
    // over the column's)
    val drag = rememberListDrag(s, LayerList.ROWS)
    val view = drag.view()
    val headerTop = { i: Int -> drag.top(view, i, rowTop(i)) }
    val cellBelow = { i: Int -> if (i == selRow) below else 0f }
    val latestHeaders by rememberUpdatedState(List(tl.rows.size) { headerTop(it) })
    val latestRenamingRow by rememberUpdatedState(renamingRow?.first?.let { r -> tl.rows.indexOfFirst { it.index.toInt() == r } })
    val deepest = tl.rows.maxOfOrNull { it.depth } ?: 0u
    val indent = { i: Int -> tl.rows.getOrNull(i)?.let { listIndent(it.depth, deepest, z.layerColumn) } ?: 0f }
    val latestVisible by rememberUpdatedState(bottomTop - rowsTop)
    val latestRowsTop by rememberUpdatedState(rowsTop)
    Box(
        Modifier.offset(0.dp, rowsTop.dp).size(z.layerColumn.dp, (bottomTop - rowsTop).coerceAtLeast(0f).dp).pointerInput(Unit) {
            listGestures(
                s,
                drag,
                z.layerColumn,
                visible = { latestVisible },
                pick = { _, y -> latestHeaders.indexOfFirst { y >= it && y < it + z.timelineRow }.takeIf { it >= 0 && it != latestRenamingRow } },
                onChange = { vm.changed() },
            ) { i ->
                // a tap on the selected row opens its menu
                val row = latest.rows.getOrNull(i) ?: return@listGestures
                if (row.selected) {
                    onRowMenu(row.index.toInt(), 110f, latestRowsTop + (latestHeaders.getOrNull(i) ?: 0f))
                } else {
                    s.selectLayer(row.index)
                    vm.changed()
                }
            }
        },
    )
    for (i in 0 until rowCount) {
        val y = rowsTop + headerTop(i)
        if (y >= bottomTop) continue
        // what is inside a dragged group rides along unseen
        if (view?.riding?.contains(i.toUInt()) == true) continue
        val held = view?.takeIf { it.index.toInt() == i }
        // its place stays empty while its picture is dragged
        if (held != null && !held.inPlace) continue
        // swiped: the row moved right over the strip behind it
        val swipe = held?.swipe ?: 0f
        if (swipe > 0f) SwipeStrip(indent(i), y, swipe, z.timelineRow)
        MovedRow(swipe, y, z.layerColumn, z.timelineRow + cellBelow(i), held?.scale ?: 1f, 1f) {
            RowCell(s, vm, i, tl, keys, indent(i), live = held == null || (held.scale == 1f && swipe == 0f), renamingRow = renamingRow, onRenamed = onRenamed)
        }
    }
    view?.preview?.let { p ->
        // shrinking into a group's row: the row at its size, scaled down
        val k = (p.width / z.layerColumn).coerceIn(0.001f, 1f)
        val i = view.index.toInt()
        MovedRow(p.x - z.layerColumn / 2f, rowsTop + p.y - p.height / k / 2f, z.layerColumn, p.height / k, k, p.alpha) {
            RowCell(s, vm, i, tl, keys, indent(i), live = false, renamingRow = null, onRenamed = {})
        }
        CountBadge(p.x + p.width / 2f, rowsTop + p.y - p.height / 2f, view.count)
    }

    // the ruler and the cells
    val cellsWidth = w - z.layerColumn
    Canvas(
        Modifier.offset(z.layerColumn.dp, rulerTop.dp).size(cellsWidth.dp, (bottomTop - rulerTop).dp)
            .pointerInput(Unit) {
                detectTapGestures { at ->
                    val unit = density
                    val f = frameAt(at.x / unit, frameWidth, scroll)
                    val ty = at.y / unit - z.timelineRuler
                    // a property row: a tap on a key picks it, elsewhere the row and the frame
                    val sel = latest.rows.indexOfFirst { it.selected }
                    val keyTop = if (sel >= 0) (sel + 1) * z.timelineRow else 0f
                    val k = if (sel >= 0 && ty >= keyTop) ((ty - keyTop) / z.keyRow).toInt() else -1
                    val keyRow = latestKeys.getOrNull(k)
                    if (keyRow != null) {
                        if (!(keyRow.keys.contains(f) && s.pickKey(k.toUInt(), f))) {
                            s.pickKeyRow(k.toUInt())
                            s.goToFrame(f)
                        }
                        vm.changed()
                        return@detectTapGestures
                    }
                    val shifted = if (sel >= 0 && ty >= keyTop) ty - latestKeys.size * z.keyRow else ty
                    val i = (shifted / z.timelineRow).toInt()
                    val row = if (at.y / unit >= z.timelineRuler) latest.rows.getOrNull(i) else null
                    // a tap on the selected drawing opens its menu
                    val onDrawing = row != null && row.selected && row.cells.any { it.selected && it.start <= f && f < it.start + it.length }
                    if (onDrawing) {
                        val cx = z.layerColumn + frameX(latest.frame, frameWidth, scroll) + (frameWidth - 1f) / 2f
                        onSettings(Popover.DRAWING_MENU, cx, rulerTop + z.timelineRuler + i * z.timelineRow)
                    } else {
                        if (row != null) s.selectLayer(row.index)
                        s.goToFrame(f)
                        vm.changed()
                    }
                }
            }
            .pointerInput(Unit) {
                detectHorizontalDragGestures { change, dx ->
                    change.consume()
                    scroll = (scroll - dx / density).coerceAtLeast(0f)
                }
            },
    ) {
        drawCells(s, tl, thumbs, measurer, scroll, frameWidth, keys)
    }

    // the chosen drawing's grips: dragging one retimes it, one undo step a drag
    val sel = tl.rows.indexOfFirst { it.selected }
    val chosen = tl.rows.getOrNull(sel)?.cells?.firstOrNull { it.selected }
    if (chosen != null) {
        val dx = z.layerColumn + frameX(chosen.start, frameWidth, scroll)
        val dw = cellWidth(chosen.length, frameWidth)
        val gy = rowsTop + rowTop(sel)
        for (end in listOf(false, true)) {
            val gx = if (end) dx + dw - 12f else dx
            if (gx + 12f < z.layerColumn || gx > w) continue
            Box(
                Modifier.offset(gx.dp, gy.dp).size(12.dp, z.timelineRow.dp).pointerInput(end, chosen.start, chosen.length) {
                    var moved = 0f
                    detectHorizontalDragGestures(
                        onDragStart = {
                            moved = 0f
                            s.retimeBegin(end)
                        },
                        onDragEnd = {
                            s.retimeEnd()
                            vm.changed()
                        },
                        onDragCancel = {
                            s.retimeEnd()
                            vm.changed()
                        },
                    ) { change, delta ->
                        change.consume()
                        moved += delta / density
                        s.retimeTo(kotlin.math.round(moved / frameWidth).toInt())
                        vm.changed()
                    }
                },
            )
        }
    }

    BottomBar(s, vm, w, bottomTop, tl, onAdd = { onSettings(Popover.ADD_ROW_MENU, 22f, bottomTop) }, onCurves = { onSettings(Popover.EASING, z.curvesX + 22f, bottomTop) })
}

/**
 * Row [i]'s header (the paper's after the last), inside a box its cell's size, and in keyframe mode
 * under the selected row its property rows' labels ([keys]); [live], its eye, name field and labels
 * work (else it is the lifted row or its picture).
 */
@Composable
private fun RowCell(
    s: Session,
    vm: CanvasViewModel,
    i: Int,
    tl: TimelineInfo,
    keys: List<KeyRowInfo>,
    indent: Float,
    live: Boolean,
    renamingRow: Pair<Int, String>?,
    onRenamed: () -> Unit,
) {
    val t = Look.theme
    val z = Look.sizes
    val row = tl.rows.getOrNull(i)
    val index = row?.index ?: 0u
    val selected = row?.selected == true
    val under = rgb(if (selected) t.rowSelected else if (row?.secondary == true) t.rowSecondary else t.row)
    // the row's box starts past its groups' indent; a masked row's arrow, a group's triangle and
    // folder go before its name
    var shift = indent
    Box(Modifier.size(z.layerColumn.dp, z.timelineRow.dp).padding(start = indent.dp).background(under))
    if (row?.clipped == true) {
        ClipArrow(shift, 0f, z.timelineRow)
        shift += z.clipShift
    }
    if (row?.group == true) {
        Disclosure(shift, z.timelineRow, row.collapsed, under, live) {
            s.setGroupCollapsed(LayerList.ROWS, row.index, !row.collapsed)
            vm.changed()
        }
        shift += z.groupShift
        At(14f + shift, (z.timelineRow - z.layerThumb) / 2f, z.layerThumb, z.layerThumb) {
            Canvas(Modifier.fillMaxSize()) { drawIcon(Icon.ACTION_GROUP, rgb(t.foreground), under) }
        }
        shift += z.layerThumb + 6f
    }
    Box(
        Modifier.size(z.layerColumn.dp, z.timelineRow.dp).padding(start = (14f + shift).dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (live && renamingRow != null && row != null && renamingRow.first == row.index.toInt()) {
            val focus = remember { androidx.compose.ui.focus.FocusRequester() }
            var text by remember { mutableStateOf(renamingRow.second) }
            androidx.compose.foundation.text.BasicTextField(
                text,
                onValueChange = { text = it },
                singleLine = true,
                textStyle = TextStyle(color = rgb(t.foreground), fontSize = units(15f), fontFamily = Look.family),
                cursorBrush = androidx.compose.ui.graphics.SolidColor(rgb(t.accent1)),
                keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = {
                    s.renameLayer(index, text)
                    onRenamed()
                    vm.changed()
                }),
                modifier = Modifier.focusRequester(focus),
            )
            androidx.compose.runtime.LaunchedEffect(Unit) { focus.requestFocus() }
        } else {
            Label(row?.name ?: "Background", 15f, rgb(t.foreground))
        }
    }
    val visible = row?.visible ?: tl.backgroundVisible
    if (row != null) RowMarkers(0f, 0f, z.timelineRow, row.locked, row.fillReference, z.rowEyeX, row.visible, under)
    val eye = if (visible) Icon.EYE else Icon.EYE_CLOSED
    At(z.rowEyeX, (z.timelineRow - 38f) / 2f, 38f, 38f) {
        if (live) {
            IconButton(eye, on = false, modifier = Modifier.fillMaxSize().background(under)) {
                if (row != null) s.setLayerVisible(index, !visible) else s.setBackgroundVisible(!visible)
                vm.changed()
            }
        } else {
            Canvas(Modifier.fillMaxSize().background(under)) { drawIcon(eye, rgb(t.icon), under) }
        }
    }
    if (!selected) return
    // the property rows' labels: a tap picks the row
    keys.forEachIndexed { k, key ->
        val y = z.timelineRow + k * z.keyRow
        Box(Modifier.offset(0.dp, y.dp).size(z.keyInset.dp, z.keyRow.dp).background(rgb(t.keyStrip)))
        Box(
            Modifier.offset(z.keyInset.dp, y.dp).size((z.layerColumn - z.keyInset).dp, (z.keyRow - 1f).dp)
                .background(rgb(if (key.selected) t.rowSelected else t.row), RoundedCornerShape(4.dp))
                .then(
                    if (live) {
                        Modifier.clickable {
                            s.pickKeyRow(k.toUInt())
                            vm.changed()
                        }
                    } else {
                        Modifier
                    },
                ),
        )
        At(z.keyLabelX, y, z.keyCrossX - z.keyLabelX, z.keyRow) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(key.label, 12f, rgb(t.keyLabel)) }
        }
        At(z.keyCrossX, y, z.keyRow, z.keyRow - 1f) {
            Canvas(Modifier.fillMaxSize()) { drawIcon(Icon.CROSS, rgb(t.keyLabel), rgb(t.row)) }
        }
    }
}

private fun DrawScope.drawCells(s: Session, tl: TimelineInfo, thumbs: Thumbs, measurer: TextMeasurer, scroll: Float, fw: Float, keys: List<KeyRowInfo>) {
    val t = Look.theme
    val z = Look.sizes
    val u = density
    val rulerH = z.timelineRuler * u
    val rowH = z.timelineRow * u
    val selRow = tl.rows.indexOfFirst { it.selected }
    val below = keys.size * z.keyRow * u
    fun rowY(i: Int) = rulerH + i * rowH + if (selRow in 0 until i) below else 0f
    drawRect(rgb(t.background0), topLeft = Offset(0f, rulerH), size = Size(size.width, size.height - rulerH))
    fun x(frame: UInt) = frameX(frame, fw, scroll) * u
    val first = frameAt(0f, fw, scroll)
    val last = frameAt(size.width / u, fw, scroll)
    // the ruler: ticks at the boundaries (every fourth brighter), numbers centred, the current tab
    for (f in first..last) {
        val fx = x(f)
        val strong = (f - 1u) % 4u == 0u
        drawRoundRect(
            rgb(if (strong) t.tickStrong else t.tick),
            topLeft = Offset(fx - u, rulerH - 10 * u),
            size = Size(2 * u, 10 * u),
            cornerRadius = CornerRadius(u),
        )
        val current = f == tl.frame
        if (current) {
            drawRoundRect(rgb(t.accent1), topLeft = Offset(fx, 0f), size = Size((fw + 2) * u, rulerH + 2 * u), cornerRadius = CornerRadius(4 * u))
        }
        // 14 interface units, whatever the system's font size
        val style = TextStyle(
            color = rgb(if (current) t.background2 else t.icon),
            fontSize = (14f / fontScale).sp,
            fontFamily = Look.family,
            fontWeight = if (current) androidx.compose.ui.text.font.FontWeight.SemiBold else androidx.compose.ui.text.font.FontWeight.Normal,
        )
        val text = measurer.measure(f.toString(), style)
        drawText(text, topLeft = Offset(fx + fw * u / 2 - text.size.width / 2, 15 * u - text.size.height / 2))
    }
    clipRect(0f, rulerH, size.width, size.height) {
        // the rows' cells
        tl.rows.forEachIndexed { i, row ->
            val y = rowY(i)
            if (row.group) {
                // a group's one cell, over its frames (the scene's whole length unless bounded)
                val end = if (row.spanEnd == 0u) tl.length else row.spanEnd
                val gx = x(row.spanStart)
                val gw = x(maxOf(end, row.spanStart) + 1u) - u - gx
                drawRoundRect(rgb(t.foreground).copy(alpha = z.groupCellAlpha), Offset(gx, y), Size(gw, rowH - u), CornerRadius(z.cellRadius * u))
            }
            for (cell in row.cells) {
                if (cell.clear) continue // an empty drawing shows as an empty frame
                val cx = x(cell.start)
                if (cx > size.width || cx + cellWidth(cell.length, fw) * u < 0f) continue
                val slot = IntSize(((fw - 1) * u).toInt().coerceAtLeast(1), rowH.toInt())
                val image = thumbs.get(s, row.index.toInt(), cell, slot)
                for (k in 0 until cell.length.toInt()) {
                    val sx = cx + k * fw * u
                    if (k == 0) checker(sx, y, (fw - 1) * u, rowH) else drawRect(rgb(t.cellHold), Offset(sx, y), Size((fw - 1) * u, rowH))
                    if (image != null) drawImage(image, dstOffset = IntOffset(sx.toInt(), y.toInt()), dstSize = slot)
                }
            }
        }
        // the paper's row, to the clip's end
        // the property rows: the picked one's band over the drawing, and the keys' diamonds
        if (selRow >= 0) {
            val drawing = tl.rows[selRow].cells.firstOrNull { it.selected }
            keys.forEachIndexed { k, row ->
                val y = rowY(selRow) + rowH + k * z.keyRow * u
                if (row.selected && drawing != null) {
                    drawRoundRect(rgb(t.accent3), Offset(x(drawing.start), y), Size(cellWidth(drawing.length, fw) * u, (z.keyRow - 1) * u), CornerRadius(4 * u))
                }
                for (f in row.keys) {
                    val c = Offset(x(f) + (fw - 1) * u / 2, y + z.keyRow * u / 2)
                    val r = z.keyDiamond * u / 2
                    val diamond = Path().apply {
                        moveTo(c.x, c.y - r)
                        lineTo(c.x + r, c.y)
                        lineTo(c.x, c.y + r)
                        lineTo(c.x - r, c.y)
                        close()
                    }
                    if (row.picked == f) {
                        drawPath(diamond, rgb(t.keyPicked))
                        drawPath(diamond, rgb(t.key), style = Stroke(1.5f * u))
                    } else {
                        drawPath(diamond, rgb(t.key))
                        drawPath(diamond, rgb(t.background2), style = Stroke(u))
                    }
                }
            }
        }
        if (tl.backgroundVisible) {
            val y = rowY(tl.rows.size)
            drawRect(Color.White, Offset(x(1u), y), Size(x(tl.length + 1u) - x(1u) - u, rowH - u))
        }
        // the current frame's column, tinted round the selected row's cell, which is framed
        val fx = x(tl.frame)
        val colW = (fw - 1) * u
        val sel = tl.rows.indexOfFirst { it.selected }
        val tint = { top: Float, bottom: Float ->
            if (bottom > top) {
                drawRect(Color.Black.copy(alpha = 0.6f), Offset(fx, top), Size(colW, bottom - top))
                drawRect(rgb(t.accent1).copy(alpha = 0.4f), Offset(fx, top), Size(colW, bottom - top))
            }
        }
        if (sel >= 0) {
            val by = rowY(sel)
            tint(rulerH, by)
            tint(by + rowH, size.height)
            drawRoundRect(rgb(t.accent1), Offset(fx + u, by + u), Size(colW - 2 * u, rowH - 2 * u), CornerRadius(4 * u), style = Stroke(2 * u))
            // a drawing chosen: a dark ring round it, and grips on its ends to retime it
            val chosen = tl.rows[sel].cells.firstOrNull { it.selected }
            if (chosen != null) {
                val dx = x(chosen.start)
                val dw = cellWidth(chosen.length, fw) * u
                drawRoundRect(rgb(t.retime), Offset(dx + 3 * u, by + 3 * u), Size(dw - 6 * u, rowH - 6 * u), CornerRadius(3 * u), style = Stroke(2 * u))
                for (gx in listOf(dx + 4 * u, dx + dw - 8 * u)) {
                    drawRoundRect(rgb(t.retime), Offset(gx, by + rowH / 2 - 6.5f * u), Size(4 * u, 13 * u), CornerRadius(2 * u))
                }
            }
        } else {
            tint(rulerH, size.height)
        }
    }
}

/** A 5-unit checker of the thumbnails' light and dark squares. */
private fun DrawScope.checker(x: Float, y: Float, w: Float, h: Float) {
    val t = Look.theme
    val sq = 5 * density
    drawRect(rgb(t.checkerLight), Offset(x, y), Size(w, h))
    clipRect(x, y, x + w, y + h) {
        var j = 0
        while (j * sq < h) {
            var i = j % 2
            while (i * sq < w) {
                drawRect(rgb(t.checkerDark), Offset(x + i * sq, y + j * sq), Size(sq, sq))
                i += 2
            }
            j++
        }
    }
}

@Composable
private fun Header(s: Session, vm: CanvasViewModel, w: Float, top: Float, tl: TimelineInfo, onFps: () -> Unit, onSettings: (Popover, Float, Float) -> Unit) {
    val t = Look.theme
    val z = Look.sizes
    val xs = headerLayoutFx(w, tl.hasEffects)
    val items = listOf(
        Triple(Icon.PREVIOUS_FRAME, false) { s.previousFrame() },
        Triple(Icon.NEXT_FRAME, false) { s.nextFrame() },
        Triple(Icon.ONION, tl.onionSkin) { s.setOnionSkin(!tl.onionSkin) },
        Triple(Icon.LOOP, tl.looping) { s.setLooping(!tl.looping) },
        Triple(Icon.FAST_REVERSE, false) { s.fastReverse() },
        Triple(if (tl.playing) Icon.PAUSE else Icon.PLAY, false) { s.playPause() },
        Triple(Icon.FAST_FORWARD, false) { s.fastForward() },
    )
    items.forEachIndexed { i, (icon, on, action) ->
        val width = if (i == 2 || i == 3) 51f else 50f
        // a long press on the onion skin or loop button opens its settings
        val settings: (() -> Unit)? = when (i) {
            2 -> { { onSettings(Popover.ONION, xs[i] + width / 2f, top) } }
            3 -> { { onSettings(Popover.LOOP, xs[i] + width / 2f, top) } }
            else -> null
        }
        At(xs[i], top, width, z.timelineHeader) {
            IconButton(icon, on = on, modifier = Modifier.fillMaxSize(), onLongClick = settings) {
                action()
                vm.changed()
            }
        }
    }
    At(xs[7], top, 70f, z.timelineHeader) {
        Box(Modifier.fillMaxSize().clickable { onSettings(Popover.SCENES, xs[7] + 35f, top) }, contentAlignment = Alignment.Center) {
            Label(tl.sceneName, 17f, rgb(t.icon))
        }
    }
    At(xs[8], top, 55f, z.timelineHeader) {
        Box(Modifier.fillMaxSize().clickable(onClick = onFps), contentAlignment = Alignment.Center) { Label("${tl.fps} fps", 16.5f, rgb(t.icon)) }
    }
    At(xs[9], top, 50f, z.timelineHeader) {
        IconButton(if (tl.expanded) Icon.UN_EJECT else Icon.EJECT, modifier = Modifier.fillMaxSize()) {
            s.setTimelineExpanded(!tl.expanded)
            vm.changed()
        }
    }
    // FX: effects shown or not, once a layer has some
    if (tl.hasEffects && xs.size > 10) {
        At(xs[10], top, 51f, z.timelineHeader) {
            Box(
                Modifier.fillMaxSize().clickable {
                    s.setEffectsEnabled(!tl.effectsEnabled)
                    vm.changed()
                },
                contentAlignment = Alignment.Center,
            ) {
                if (tl.effectsEnabled) {
                    Box(Modifier.size(z.highlight.dp).background(rgb(t.accent3), RoundedCornerShape(z.highlightRadius.dp)))
                }
                Label("FX", 20f, rgb(if (tl.effectsEnabled) t.foreground else t.icon), semibold = true)
            }
        }
    }
}

@Composable
private fun BottomBar(s: Session, vm: CanvasViewModel, w: Float, top: Float, tl: TimelineInfo, onAdd: () -> Unit, onCurves: () -> Unit) {
    val t = Look.theme
    val z = Look.sizes
    At(0f, top, 44f, 44f) {
        IconButton(Icon.ADD, modifier = Modifier.fillMaxSize()) { onAdd() }
    }
    At(220f, top, 44f, 44f) {
        IconButton(Icon.MAGNET, on = tl.magnetic, modifier = Modifier.fillMaxSize()) {
            s.setMagnetic(!tl.magnetic)
            vm.changed()
        }
    }
    At(264f, top, 44f, 44f) { IconButton(Icon.HIERARCHY, modifier = Modifier.fillMaxSize()) {} }
    At(308f, top, 44f, 44f) {
        IconButton(Icon.KEYFRAME, on = tl.keyframeMode, modifier = Modifier.fillMaxSize()) {
            s.setKeyframeMode(!tl.keyframeMode)
            vm.changed()
        }
    }
    // a key picked: the curves and the keyframe buttons
    val picked = remember(vm.version, tl.keyframeMode) { tl.keyframeMode && s.keyPicked() }
    if (picked) {
        At(z.curvesX, top, 44f, 44f) { IconButton(Icon.CURVES, modifier = Modifier.fillMaxSize()) { onCurves() } }
        val deleteX = w - z.deleteKeyWidth - 20f
        val keyButtons = listOf(
            Triple("Add Keyframe", deleteX - 40f - z.addKeyWidth, z.addKeyWidth) to { s.addKeyframe() },
            Triple("Delete Keyframe", deleteX, z.deleteKeyWidth) to { s.deleteKeyframe() },
        )
        for ((place, action) in keyButtons) {
            val (text, x, width) = place
            At(x, top, width, 44f) {
                Box(
                    Modifier.fillMaxSize().clickable {
                        action()
                        vm.changed()
                    },
                    contentAlignment = Alignment.Center,
                ) { Label(text, 16.5f, rgb(t.icon)) }
            }
        }
        return
    }
    val texts = listOf(
        Triple("Add Drawing", w - 349f, 106f) to { s.addDrawing() },
        Triple("Duplicate", w - 206f, 82f) to { s.duplicateDrawing() },
        Triple("Extend", w - 87f, 63f) to { s.extendDrawing() },
    )
    for ((place, action) in texts) {
        val (text, x, width) = place
        At(x, top, width, 44f) {
            Box(
                Modifier.fillMaxSize().clickable {
                    action()
                    vm.changed()
                },
                contentAlignment = Alignment.Center,
            ) { Label(text, if (text == "Add Drawing") 17.5f else 16f, rgb(t.icon)) }
        }
    }
}
