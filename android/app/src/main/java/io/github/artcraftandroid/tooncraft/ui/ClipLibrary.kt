package io.github.artcraftandroid.tooncraft.ui

import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.ClipAction
import io.github.artcraftandroid.tooncraft.core.ClipAddItem
import io.github.artcraftandroid.tooncraft.core.ClipLibraryItem
import io.github.artcraftandroid.tooncraft.core.ClipLibraryView
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.LibraryTab
import io.github.artcraftandroid.tooncraft.core.ProjectConfig
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.SortOrder
import io.github.artcraftandroid.tooncraft.core.ViewMode
import io.github.artcraftandroid.tooncraft.core.clipActionLabel
import io.github.artcraftandroid.tooncraft.core.clipAddLabel
import io.github.artcraftandroid.tooncraft.core.clipAddMenu
import io.github.artcraftandroid.tooncraft.core.descriptionFrame
import io.github.artcraftandroid.tooncraft.core.gridLayout
import io.github.artcraftandroid.tooncraft.core.librarySizes
import io.github.artcraftandroid.tooncraft.core.librarySorts
import io.github.artcraftandroid.tooncraft.core.libraryTabLabel
import io.github.artcraftandroid.tooncraft.core.libraryTabs
import io.github.artcraftandroid.tooncraft.core.selectBarLayout
import io.github.artcraftandroid.tooncraft.core.thumbFrame
import java.nio.ByteBuffer

/** The Library's popovers. */
private enum class ClipPop { VIEW, ADD }

/** The clips' pictures, made once per version and size. */
private class ClipThumbs {
    private val kept = HashMap<ULong, Triple<ULong, Pair<Int, Int>, ImageBitmap>>()

    fun get(s: Session, item: ClipLibraryItem, w: Int, h: Int): ImageBitmap? {
        kept[item.id]?.let { (version, size, image) -> if (version == item.version && size == (w to h)) return image }
        val t = s.clipThumbnail(item.id, w.coerceAtLeast(1).toUInt(), h.coerceAtLeast(1).toUInt()) ?: return null
        val bitmap = Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.pixels))
        return bitmap.asImageBitmap().also { kept[item.id] = Triple(item.version, w to h, it) }
    }
}

private val quiet = MutableInteractionSource()

/**
 * The Library sheet over the editor: the header (Select, the view mode, add folder, "+"), the title,
 * the tabs, the search field, the clips as a grid or a list, select mode with its bar, the view
 * popover, the "+" menu and the New Animation Clip sheet. What each does, and the sizes, are the
 * core's (`editor::clip_library`, `clips_api`, the projects screen's `projects`).
 */
@Composable
fun ClipLibrarySheet(s: Session, vm: CanvasViewModel, w: Float, h: Float, onClose: () -> Unit) {
    val k = Look.projects
    val z = Projects.sizes
    val lz = remember { librarySizes() }
    val view = remember(vm.version) { s.clipLibrary() }
    val thumbs = remember { ClipThumbs() }
    var pull by remember { mutableFloatStateOf(0f) }
    var popover by remember { mutableStateOf<ClipPop?>(null) }
    var form by remember { mutableStateOf<ProjectConfig?>(null) }
    var renaming by remember { mutableStateOf<Pair<ULong, String>?>(null) }
    BackHandler {
        when {
            form != null -> form = null
            popover != null -> popover = null
            else -> onClose()
        }
    }
    val blocked = form != null || popover != null
    val top = lz.sheetTop + pull.coerceAtLeast(0f)
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = Look.theme.dim.toFloat() / 255f)).blockTouches())
    Box(
        Modifier.offset(0.dp, top.dp).size(w.dp, (h - top).coerceAtLeast(0f).dp)
            .background(rgb(k.background), RoundedCornerShape(topStart = lz.sheetRadius.dp, topEnd = lz.sheetRadius.dp)).blockTouches(),
    )

    // the cells, under the search field, scrolled
    val barH = if (view.selecting) z.selectBar else 0f
    val areaTop = top + z.listTop
    val grid = gridLayout(w)
    val columns = grid.columns.toInt().coerceAtLeast(1)
    val contentH = when (view.view) {
        ViewMode.GRID -> {
            val rows = (view.items.size + columns - 1) / columns
            z.gridTop - z.listTop + rows * grid.pitch - (grid.pitch - Projects.CELL_HEIGHT) + z.bottomInset
        }
        ViewMode.LIST -> view.items.size * z.listRow
    }
    Box(Modifier.offset(0.dp, areaTop.dp).size(w.dp, (h - areaTop - barH).coerceAtLeast(0f).dp).verticalScroll(rememberScrollState())) {
        Box(Modifier.size(w.dp, contentH.coerceAtLeast(0f).dp)) {
            view.items.forEachIndexed { i, item ->
                when (view.view) {
                    ViewMode.GRID -> {
                        val x = z.inset + (i % columns) * (grid.cellWidth + grid.gap)
                        val y = z.gridTop - z.listTop + (i / columns) * grid.pitch
                        ClipCell(s, vm, thumbs, view, item, x, y, grid.cellWidth, grid.thumbHeight, renaming, blocked, onRename = { renaming = it }, onClose = onClose)
                    }
                    ViewMode.LIST -> ClipRow(s, vm, thumbs, view, item, i * z.listRow, w, renaming, blocked, onRename = { renaming = it }, onClose = onClose)
                }
            }
        }
    }

    // the title's band: pulled down far enough, the sheet closes
    Box(
        Modifier.offset(0.dp, top.dp).size((w / 2f).dp, z.header.dp).pointerInput(Unit) {
            detectVerticalDragGestures(
                onDragEnd = { if (pull > 80f) onClose() else pull = 0f },
                onDragCancel = { pull = 0f },
            ) { change, dy ->
                change.consume()
                pull += dy / density
            }
        },
    )

    // the header, right-aligned: Select (in Import's place on the projects screen), the view mode,
    // add folder, "+"
    At(w - lz.selectRight - lz.selectWidth, top, lz.selectWidth, z.header) {
        Box(Modifier.fillMaxSize().clickable(enabled = !blocked) {
            s.setLibrarySelecting(!view.selecting)
            renaming = null
            vm.changed()
        }, contentAlignment = Alignment.Center) {
            Text(if (view.selecting) "Done" else "Select", color = rgb(k.headerText), fontSize = units(z.headerTextSize), fontFamily = Look.family, maxLines = 1, softWrap = false)
        }
    }
    val gaps = listOf(145f, 70f, 0f)
    val modeIcon = if (view.view == ViewMode.LIST) Icon.LIST else Icon.GRID
    listOf(modeIcon, Icon.ADD_FOLDER, Icon.ADD).forEachIndexed { i, icon ->
        At(w - gaps[i] - z.header, top, z.header, z.header) {
            Canvas(Modifier.fillMaxSize().clickable(enabled = !blocked) {
                when (i) {
                    0 -> popover = ClipPop.VIEW
                    // folders aren't made yet
                    1 -> {}
                    else -> popover = ClipPop.ADD
                }
            }) { drawIcon(icon, rgb(k.headerText), rgb(k.background)) }
        }
    }

    // the title and the tabs
    TextAt(z.titleX, top + z.titleMid, "Library", z.titleSize, rgb(k.title), FontWeight.Bold, width = 170f)
    val segLeft = (w - lz.segmentsWidth) / 2f
    val segTop = top + lz.segmentsTop
    Box(Modifier.offset(segLeft.dp, segTop.dp).size(lz.segmentsWidth.dp, lz.segmentsHeight.dp).background(rgb(k.segments), RoundedCornerShape(z.segmentRadius.dp)))
    val tabs = libraryTabs()
    val partW = lz.segmentsWidth / tabs.size.coerceAtLeast(1)
    val chosen = tabs.indexOf(view.tab).coerceAtLeast(0)
    tabs.forEachIndexed { i, tab ->
        val partX = segLeft + i * partW
        if (i > 0 && i != chosen && i - 1 != chosen) {
            Box(Modifier.offset((partX - 0.75f).dp, (segTop + 8f).dp).size(1.5.dp, (lz.segmentsHeight - 16f).dp).background(rgb(Look.theme.segmentDivider)))
        }
        At(partX, segTop, partW, lz.segmentsHeight) {
            Box(Modifier.fillMaxSize().clickable(enabled = !blocked) {
                s.setLibraryTab(tab)
                vm.changed()
            }, contentAlignment = Alignment.Center) {
                if (i == chosen) {
                    Box(
                        Modifier.size((partW - 2 * z.segmentInset).dp, (lz.segmentsHeight - 2 * z.segmentInset).dp)
                            .background(rgb(k.segmentSelected), RoundedCornerShape((z.segmentRadius - z.segmentInset).dp)),
                    )
                }
                Text(libraryTabLabel(tab), color = rgb(Look.theme.text), fontSize = units(z.segmentTextSize), fontFamily = Look.family, fontWeight = FontWeight.Medium, maxLines = 1)
            }
        }
    }

    // the search field
    ClipSearchField(s, vm, view, z.inset, top + z.searchTop, w - 2 * z.inset)

    if (view.selecting) ClipSelectBar(s, vm, view, w, h, blocked, onRename = { renaming = it }, onClose = onClose)

    when (popover) {
        ClipPop.VIEW -> ClipViewPopover(s, vm, view, w - gaps[0] - z.header / 2f, top + z.header) { popover = null }
        ClipPop.ADD -> ClipAddMenu(w, w - z.header / 2f, top + z.header, onClose = { popover = null }) { item ->
            popover = null
            // importing pictures and films into the Library isn't made yet
            if (item == ClipAddItem.CREATE_CLIP) {
                s.setLibraryTab(LibraryTab.ANIMATION_CLIPS)
                form = s.animationClipConfig()
                vm.changed()
            }
        }
        null -> {}
    }
    form?.let { start ->
        ConfigSheet(w, h, "New Animation Clip", start, emptyList(), onClose = { form = null }) { config ->
            form = null
            if (s.createAnimationClip(config)) onClose() else vm.changed()
        }
    }
}

@Composable
private fun ClipSearchField(s: Session, vm: CanvasViewModel, view: ClipLibraryView, x: Float, y: Float, w: Float) {
    val k = Look.projects
    val z = Projects.sizes
    Box(Modifier.offset(x.dp, y.dp).size(w.dp, z.searchHeight.dp).background(rgb(k.searchFill), RoundedCornerShape(z.searchRadius.dp)))
    At(x + z.searchGlyphX + 8.25f - 25f, y + z.searchHeight / 2f - 25f, 50f, 50f) {
        Canvas(Modifier.fillMaxSize()) { drawIcon(Icon.SEARCH, rgb(k.searchGlyph), rgb(k.searchFill)) }
    }
    var text by remember { mutableStateOf(view.search) }
    Box(Modifier.offset((x + 34f).dp, y.dp).size((w - 40f).dp, z.searchHeight.dp), contentAlignment = Alignment.CenterStart) {
        BasicTextField(
            text,
            onValueChange = {
                text = it
                s.setLibrarySearch(it)
                vm.changed()
            },
            singleLine = true,
            textStyle = TextStyle(color = rgb(k.title), fontSize = units(16.5f), fontFamily = Look.family),
            cursorBrush = SolidColor(rgb(Look.theme.accent1)),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        )
    }
}

/** A clip's picture in the box at ([x], [y]), [w] by [h], on white. */
@Composable
private fun ClipPicture(s: Session, thumbs: ClipThumbs, item: ClipLibraryItem, x: Float, y: Float, w: Float, h: Float, selected: Boolean) {
    val k = Look.projects
    val z = Projects.sizes
    val shape = RoundedCornerShape(z.thumbRadius.dp)
    val density = LocalDensity.current.density
    val (pw, ph) = (w * density).toInt() to (h * density).toInt()
    val image = remember(item.id, item.version, pw, ph) { thumbs.get(s, item, pw, ph) }
    Canvas(Modifier.offset(x.dp, y.dp).size(w.dp, h.dp).clip(shape).background(Color.White)) {
        image?.let { drawImage(it, dstOffset = IntOffset.Zero, dstSize = IntSize(size.width.toInt(), size.height.toInt())) }
    }
    if (selected) Box(Modifier.offset(x.dp, y.dp).size(w.dp, h.dp).border(z.checkBorder.dp, rgb(k.checkFill), shape))
}

/** The name under a cell, or its field while it is renamed in place. */
@Composable
private fun ClipName(
    s: Session,
    vm: CanvasViewModel,
    item: ClipLibraryItem,
    x: Float,
    y: Float,
    w: Float,
    renaming: Pair<ULong, String>?,
    tappable: Boolean,
    onRename: (Pair<ULong, String>?) -> Unit,
) {
    val k = Look.projects
    val z = Projects.sizes
    if (renaming?.first == item.id) {
        val focus = remember { FocusRequester() }
        var text by remember { mutableStateOf(renaming.second) }
        var focused by remember { mutableStateOf(false) }
        val commit = {
            onRename(null)
            s.renameClip(item.id, text)
            vm.changed()
        }
        Box(Modifier.offset(x.dp, y.dp).size(w.dp, z.nameHeight.dp), contentAlignment = Alignment.CenterStart) {
            BasicTextField(
                text,
                onValueChange = { text = it },
                singleLine = true,
                textStyle = TextStyle(color = rgb(k.name), fontSize = units(z.nameSize), fontFamily = Look.family, fontWeight = FontWeight.Medium),
                cursorBrush = SolidColor(rgb(Look.theme.accent1)),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { commit() }),
                modifier = Modifier.focusRequester(focus).onFocusChanged {
                    if (focused && !it.isFocused) commit()
                    focused = it.isFocused
                },
            )
        }
        LaunchedEffect(Unit) { focus.requestFocus() }
        return
    }
    Box(
        Modifier.offset(x.dp, y.dp).size(w.dp, z.nameHeight.dp).clickable(enabled = tappable, interactionSource = quiet, indication = null) {
            onRename(item.id to item.name)
        },
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(item.name, color = rgb(k.name), fontSize = units(z.nameSize), fontFamily = Look.family, fontWeight = FontWeight.Medium, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis)
    }
}

@OptIn(ExperimentalFoundationApi::class)
private fun Modifier.clipPress(s: Session, vm: CanvasViewModel, item: ClipLibraryItem, blocked: Boolean, onClose: () -> Unit): Modifier =
    combinedClickable(
        enabled = !blocked,
        interactionSource = null,
        indication = null,
        onLongClick = {
            s.libraryLongPress(item.id)
            vm.changed()
        },
        onClick = { if (s.libraryTap(item.id)) onClose() else vm.changed() },
    )

@Composable
private fun ClipCell(
    s: Session,
    vm: CanvasViewModel,
    thumbs: ClipThumbs,
    view: ClipLibraryView,
    item: ClipLibraryItem,
    x: Float,
    y: Float,
    cellW: Float,
    thumbH: Float,
    renaming: Pair<ULong, String>?,
    blocked: Boolean,
    onRename: (Pair<ULong, String>?) -> Unit,
    onClose: () -> Unit,
) {
    val k = Look.projects
    val z = Projects.sizes
    val frame = thumbFrame(cellW, item.width, item.height)
    val tx = x + frame.getOrElse(0) { 0f }
    val tw = frame.getOrElse(1) { cellW }
    Box(Modifier.offset(tx.dp, y.dp).size(tw.dp, thumbH.dp).clipPress(s, vm, item, blocked, onClose))
    ClipPicture(s, thumbs, item, tx, y, tw, thumbH, view.selecting && item.selected)
    if (view.selecting) CheckCircle(x + cellW / 2f, y + z.checkY, item.selected)
    val desc = descriptionFrame(cellW, tw)
    val dx = x + desc.getOrElse(0) { 0f }
    val dw = desc.getOrElse(1) { cellW }
    ClipName(s, vm, item, dx, y + thumbH + z.nameGap, dw, renaming, !blocked && !view.selecting, onRename)
    TextAt(dx, y + thumbH + z.detailMid, item.detail, z.detailSize, rgb(k.detail), width = dw)
}

@Composable
private fun ClipRow(
    s: Session,
    vm: CanvasViewModel,
    thumbs: ClipThumbs,
    view: ClipLibraryView,
    item: ClipLibraryItem,
    y: Float,
    w: Float,
    renaming: Pair<ULong, String>?,
    blocked: Boolean,
    onRename: (Pair<ULong, String>?) -> Unit,
    onClose: () -> Unit,
) {
    val k = Look.projects
    val z = Projects.sizes
    Box(Modifier.offset(0.dp, y.dp).size((z.listTextX - 4f).dp, z.listRow.dp).clipPress(s, vm, item, blocked, onClose))
    val tx = z.listThumbX
    val ty = y + z.listThumbY
    ClipPicture(s, thumbs, item, tx, ty, z.listThumb, z.listThumb, false)
    if (view.selecting) CheckCircle(tx + z.listThumb / 2f, ty + z.listThumb / 2f, item.selected)
    ClipName(s, vm, item, z.listTextX, y + z.listNameMid - z.nameHeight / 2f, w - z.listTextX - z.inset, renaming, !blocked && !view.selecting, onRename)
    TextAt(z.listTextX, y + z.listDetailMid, item.detail, z.detailSize, rgb(k.detail), width = w - z.listTextX - z.inset)
    Box(Modifier.offset(z.listTextX.dp, (y + z.listRow - 1f).dp).size((w - z.listTextX - z.inset).dp, 1.dp).background(rgb(k.separator)))
}

/** Select mode's bar at the bottom: Insert, Edit, Rename, Export, Duplicate, Delete. */
@Composable
private fun ClipSelectBar(
    s: Session,
    vm: CanvasViewModel,
    view: ClipLibraryView,
    w: Float,
    h: Float,
    blocked: Boolean,
    onRename: (Pair<ULong, String>?) -> Unit,
    onClose: () -> Unit,
) {
    val k = Look.projects
    val z = Projects.sizes
    val barTop = h - z.selectBar
    Box(Modifier.offset(0.dp, barTop.dp).size(w.dp, z.selectBar.dp).background(rgb(k.bar)).blockTouches())
    val shown = view.actions.filter { it.shown }
    val labels = shown.map { clipActionLabel(it.action) }
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current.density
    val style = TextStyle(fontSize = units(z.selectTextSize), fontFamily = Look.family)
    val widths = labels.map { measurer.measure(it, style).size.width / density }
    val xs = selectBarLayout(w, widths)
    shown.forEachIndexed { i, a ->
        val tw = widths.getOrElse(i) { 40f }
        val pad = 6.5f
        At(xs.getOrElse(i) { 0f } - pad, barTop, tw + 2 * pad, z.selectBar) {
            Box(Modifier.fillMaxSize().clickable(enabled = a.enabled && !blocked) {
                val one = s.libraryCheckedOne()
                val name = view.items.firstOrNull { it.id == one }?.name
                val close = s.libraryAction(a.action)
                if (a.action == ClipAction.RENAME && one != null && name != null) onRename(one to name)
                if (close) onClose() else vm.changed()
            }, contentAlignment = Alignment.Center) {
                Text(labels.getOrElse(i) { "" }, color = rgb(if (a.enabled) k.barText else k.barTextDisabled), fontSize = units(z.selectTextSize), fontFamily = Look.family, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A popover card at ([left], [top]) with its arrow pointing up at ([tipX], [tipY]). */
@Composable
private fun CardWithArrow(left: Float, top: Float, width: Float, height: Float, tipX: Float, tipY: Float) {
    val k = Look.projects
    val z = Projects.sizes
    Box(
        Modifier.offset(left.dp, top.dp).size(width.dp, height.dp)
            .background(rgb(k.background), RoundedCornerShape(z.popoverRadius.dp))
            .border(1.dp, rgb(k.popoverBorder), RoundedCornerShape(z.popoverRadius.dp))
            .blockTouches(),
    )
    At(tipX - z.arrowBase / 2f, tipY, z.arrowBase, z.arrow + 1f) {
        Canvas(Modifier.fillMaxSize()) {
            val path = Path().apply {
                moveTo(0f, size.height)
                lineTo(size.width / 2f, 0f)
                lineTo(size.width, size.height)
            }
            drawPath(Path().apply { addPath(path); close() }, rgb(k.background))
            drawPath(path, rgb(k.popoverBorder), style = Stroke(width = density))
        }
    }
}

/** The view popover under the view mode button ([anchorX], [anchorY] its bottom middle). */
@Composable
private fun ClipViewPopover(s: Session, vm: CanvasViewModel, view: ClipLibraryView, anchorX: Float, anchorY: Float, onClose: () -> Unit) {
    val k = Look.projects
    val z = Projects.sizes
    Box(Modifier.fillMaxSize().clickable(interactionSource = quiet, indication = null, onClick = onClose))
    val sorts = librarySorts()
    val tipY = anchorY + 1.5f
    val left = anchorX - z.popoverWidth / 2f
    val top = tipY + z.arrow
    val height = 2 * z.popoverPad + (2 + sorts.size) * z.popoverRow + 2 * z.popoverGap + 1f + z.popoverSection
    CardWithArrow(left, top, z.popoverWidth, height, anchorX, tipY)
    var y = top + z.popoverPad
    @Composable
    fun Row(label: String, icon: Icon?, onTap: () -> Unit) {
        val rowY = y
        At(left, rowY, z.popoverWidth, z.popoverRow) { Box(Modifier.fillMaxSize().clickable(onClick = onTap)) }
        if (icon != null) {
            At(left + z.popoverIconX + 20f - 25f, rowY + z.popoverRow / 2f - 25f, 50f, 50f) {
                Canvas(Modifier.fillMaxSize()) { drawIcon(icon, rgb(k.title), rgb(k.background)) }
            }
        }
        TextAt(left + z.popoverLabelX, rowY + z.popoverRow / 2f, label, z.popoverTextSize, rgb(k.title), width = z.popoverWidth - z.popoverLabelX)
        y += z.popoverRow
    }
    Row("Grid", Icon.GRID) {
        s.setLibraryView(ViewMode.GRID)
        vm.changed()
    }
    Row("List", Icon.LIST) {
        s.setLibraryView(ViewMode.LIST)
        vm.changed()
    }
    y += z.popoverGap
    Box(Modifier.offset(left.dp, y.dp).size(z.popoverWidth.dp, 1.dp).background(rgb(k.popoverSeparator)))
    y += 1f + z.popoverGap
    TextAt(left + 15.5f, y + z.popoverSection / 2f, "Sort by", z.popoverSectionSize, rgb(k.title), width = z.popoverWidth - 20f)
    y += z.popoverSection
    for (order in sorts) {
        val label = when (order) {
            SortOrder.NAME -> "Name"
            SortOrder.LAST_MODIFIED -> "Last Modified"
            SortOrder.LAST_CREATED -> "Last Created"
            SortOrder.KIND -> "Kind"
        }
        Row(label, if (view.sort == order) Icon.TICK else null) {
            s.setLibrarySort(order)
            vm.changed()
        }
    }
}

/** The "+" menu under the "+" button ([anchorX], [anchorY] its bottom middle), its right edge near the screen's. */
@Composable
private fun ClipAddMenu(w: Float, anchorX: Float, anchorY: Float, onClose: () -> Unit, onPick: (ClipAddItem) -> Unit) {
    val k = Look.projects
    val z = Projects.sizes
    val lz = remember { librarySizes() }
    Box(Modifier.fillMaxSize().clickable(interactionSource = quiet, indication = null, onClick = onClose))
    val groups = clipAddMenu()
    val rows = groups.sumOf { it.size }
    val height = 2 * lz.menuPad + rows * lz.menuRow + (groups.size - 1).coerceAtLeast(0) * (2 * lz.menuGap + 1f)
    val tipY = anchorY + 1.5f
    val right = maxOf(w - 9.5f, anchorX + 20f)
    val left = right - lz.menuWidth
    val top = tipY + z.arrow
    CardWithArrow(left, top, lz.menuWidth, height, anchorX, tipY)
    var y = top + lz.menuPad
    groups.forEachIndexed { g, group ->
        if (g > 0) {
            y += lz.menuGap
            Box(Modifier.offset(left.dp, y.dp).size(lz.menuWidth.dp, 1.dp).background(rgb(k.popoverSeparator)))
            y += 1f + lz.menuGap
        }
        for (item in group) {
            val rowY = y
            At(left, rowY, lz.menuWidth, lz.menuRow) { Box(Modifier.fillMaxSize().clickable { onPick(item) }) }
            val icon = when (item) {
                ClipAddItem.CREATE_CLIP -> Icon.ADD
                ClipAddItem.IMPORT_PHOTOS -> Icon.EXPORT_IMAGE
                ClipAddItem.IMPORT_FILES -> Icon.EXPORT_PROJECT
            }
            At(left + lz.menuIconX - 25f, rowY + lz.menuRow / 2f - 25f, 50f, 50f) {
                Canvas(Modifier.fillMaxSize()) { drawIcon(icon, rgb(k.title), rgb(k.background)) }
            }
            TextAt(left + lz.menuLabelX, rowY + lz.menuRow / 2f, clipAddLabel(item), lz.menuTextSize, rgb(k.title), width = lz.menuWidth - lz.menuLabelX)
            y += lz.menuRow
        }
    }
}
