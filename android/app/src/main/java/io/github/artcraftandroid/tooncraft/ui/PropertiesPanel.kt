package io.github.artcraftandroid.tooncraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.BlendPicker
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.RowAction
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.brushSizes

/** A card: the panel's lighter fill, round corners, its title at the top. */
@Composable
private fun Card(x: Float, y: Float, w: Float, h: Float, title: String) {
    Box(Modifier.offset(x.dp, y.dp).size(w.dp, h.dp).background(rgb(0x242424u), RoundedCornerShape(10.dp)).padding(start = 15.dp, top = 13.dp)) {
        Label(title, 16.3f, rgb(0xB2B2B2u), semibold = true)
    }
}

/** The opacity row: caption and percentage, and a slider under them. */
@Composable
private fun OpacityRow(x: Float, y: Float, w: Float, value: Float, onValue: (Float) -> Unit) {
    val t = Look.theme
    val change by rememberUpdatedState(onValue)
    At(x + 15f, y + 4f, w - 30f, 20f) {
        Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Label("Opacity", 14f, rgb(0xB5B5B5u)) }
            Label("${(value * 100f).toInt()}%", 15f, rgb(t.foreground))
        }
    }
    At(x + 15f, y + 28f, w - 30f, 24f) {
        Canvas(
            Modifier.fillMaxSize().pointerInput(Unit) {
                fun at(px: Float) = (px / size.width).coerceIn(0f, 1f)
                awaitEachGesture {
                    val down = awaitFirstDown()
                    change(at(down.position.x))
                    drag(down.id) {
                        change(at(it.position.x))
                        it.consume()
                    }
                }
            },
        ) {
            val u = density
            val cy = size.height / 2
            val px = size.width * value.coerceIn(0f, 1f)
            drawRoundRect(Color(0xFF606060), Offset(0f, cy - 2 * u), Size(size.width, 4 * u), CornerRadius(2 * u))
            drawRoundRect(rgb(t.sliderFill), Offset(0f, cy - 2 * u), Size(px, 4 * u), CornerRadius(2 * u))
            drawCircle(rgb(t.foreground), 6 * u, Offset(px, cy))
        }
    }
}

/** A slider of whole numbers from [min] to [max], its caption and value above it, as the opacity row. */
@Composable
private fun NumberRow(x: Float, y: Float, w: Float, label: String, value: UInt, min: UInt, max: UInt, onValue: (UInt) -> Unit) {
    val t = Look.theme
    val change by rememberUpdatedState(onValue)
    val span = (max - min).toFloat().coerceAtLeast(1f)
    At(x + 15f, y + 4f, w - 30f, 20f) {
        Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Label(label, 14f, rgb(0xB5B5B5u)) }
            Label("$value", 15f, rgb(t.foreground))
        }
    }
    At(x + 15f, y + 28f, w - 30f, 24f) {
        Canvas(
            Modifier.fillMaxSize().pointerInput(Unit) {
                fun at(px: Float) = min + kotlin.math.round((px / size.width).coerceIn(0f, 1f) * span).toUInt()
                awaitEachGesture {
                    val down = awaitFirstDown()
                    change(at(down.position.x))
                    drag(down.id) {
                        change(at(it.position.x))
                        it.consume()
                    }
                }
            },
        ) {
            val u = density
            val cy = size.height / 2
            val px = size.width * ((value.coerceIn(min, max) - min).toFloat() / span)
            drawRoundRect(Color(0xFF606060), Offset(0f, cy - 2 * u), Size(size.width, 4 * u), CornerRadius(2 * u))
            drawRoundRect(rgb(t.sliderFill), Offset(0f, cy - 2 * u), Size(px, 4 * u), CornerRadius(2 * u))
            drawCircle(rgb(t.foreground), 6 * u, Offset(px, cy))
        }
    }
}

/** A caption and a value with a chevron (a list it would open). */
@Composable
private fun ChoiceRow(x: Float, y: Float, w: Float, label: String, value: String, onTap: (() -> Unit)? = null) {
    val t = Look.theme
    At(x + 15f, y, w - 30f, 47f) {
        val tap = if (onTap != null) Modifier.clickable(onClick = onTap) else Modifier
        Row(Modifier.fillMaxSize().then(tap), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Label(label, 14f, rgb(0xB5B5B5u)) }
            Label("$value ›", 17f, rgb(t.foreground))
        }
    }
}

/** The app's switch: 51 by 31, off grey, on the accent, a white knob. */
@Composable
private fun Switch(x: Float, y: Float, on: Boolean, onTap: () -> Unit) {
    At(x, y, 51f, 31f) {
        Canvas(Modifier.fillMaxSize().clickable(onClick = onTap)) {
            val u = density
            drawRoundRect(if (on) rgb(Look.theme.accent1) else rgb(0x454545u), cornerRadius = CornerRadius(15.5f * u))
            drawCircle(Color.White, 13.5f * u, Offset(if (on) size.width - 15.5f * u else 15.5f * u, size.height / 2))
        }
    }
}

/**
 * The Properties panel from [top] to [bottom]: the drawing layer or its animation layer ([tab],
 * changed by [onTab]), the Effects card with the selected effect's settings (and the Add Effect
 * page over the panel), Blending (opacity, blend mode), the drawing layer's Transform and, for the
 * animation layer, Playback. A group of rows shows alone, with no tabs: its Effects, Blending and
 * Transform. A colour well opens the colour picker at the point [onColourWell] gets.
 */
@Composable
fun PropertiesPanel(
    s: Session,
    vm: CanvasViewModel,
    w: Float,
    top: Float,
    bottom: Float,
    tab: Int,
    onTab: (Int) -> Unit,
    onColourWell: (Float, Float) -> Unit,
) {
    val t = Look.theme
    val z = Look.sizes
    var adding by remember { mutableStateOf(false) }
    var blending by remember { mutableStateOf(false) }
    var looping by remember { mutableStateOf(false) }
    var symbolLooping by remember { mutableStateOf(false) }
    var clips by remember { mutableStateOf(false) }
    val version = vm.version
    val left = w - z.sideBar - z.panelWidth
    val cw = z.panelWidth - 14f
    Box(Modifier.offset(left.dp, top.dp).size(z.panelWidth.dp, (bottom - top).dp).background(rgb(t.background1)).blockTouches())
    At(left + 15.5f, top, 200f, z.panelHeader) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label("Properties", 20.6f, rgb(t.panelTitle), semibold = true) }
    }
    // the drawing layer's tab is named by its kind; a group of rows shows alone, with no tabs
    val labels = remember(version) { s.propertyTabs() }
    val alone = labels.isEmpty()
    val row = alone || tab == 1
    if (!alone) {
        At(left + 7f, top + 50f, cw, 32f) {
            Row(Modifier.fillMaxSize().background(rgb(0x383838u), RoundedCornerShape(8.dp)).padding(2.dp)) {
                labels.forEachIndexed { i, text ->
                    Box(
                        Modifier.weight(1f).fillMaxHeight().background(if (i == tab) rgb(0x737373u) else Color.Transparent, RoundedCornerShape(7.dp)).clickable { onTab(i) },
                        contentAlignment = Alignment.Center,
                    ) { Label(text, 13.5f, Color.White, semibold = true) }
                }
            }
        }
    }
    if (adding) {
        AddEffectPage(s, vm, left, top, z.panelWidth, bottom - top, row) { adding = false }
        return
    }
    if (blending) {
        PickerPage(vm, left, top, z.panelWidth, bottom - top, row, load = { s.blendPicker(row) }, pick = { s.chooseBlend(row, it) }) { blending = false }
        return
    }
    if (looping) {
        PickerPage(vm, left, top, z.panelWidth, bottom - top, "loop", load = { s.loopPicker() }, pick = { s.chooseLoop(it) }) { looping = false }
        return
    }
    if (symbolLooping) {
        PickerPage(vm, left, top, z.panelWidth, bottom - top, "symbol loop", load = { s.symbolLoopPicker() }, pick = { s.chooseSymbolLoop(it) }) { symbolLooping = false }
        return
    }
    if (clips) {
        PickerPage(vm, left, top, z.panelWidth, bottom - top, "symbol clip", load = { s.symbolClipPicker() }, pick = { s.chooseSymbolClip(it) }) { clips = false }
        return
    }
    val cardsTop = if (alone) top + 50f else top + 94f
    var y = EffectsCards(s, vm, left + 7f, cardsTop, cw, row, onAdd = { adding = true }, onColourWell = onColourWell) + 12f
    if (y + 150f > bottom) return
    Card(left + 7f, y, cw, 150f, "Blending")
    if (row) {
        val o = remember(version) { s.layerOpacity() }
        OpacityRow(left + 7f, y + 40f, cw, o) {
            s.setLayerOpacity(it)
            vm.changed()
        }
    } else {
        val o = remember(version) { s.drawingLayerOpacity() }
        if (o != null) {
            OpacityRow(left + 7f, y + 40f, cw, o) {
                s.setDrawingLayerOpacity(it)
                vm.changed()
            }
        }
    }
    val blend = remember(version, row) { s.blendPicker(row) }
    if (blend != null) ChoiceRow(left + 7f, y + 103f, cw, "Blend Mode", blend.label) { blending = true }
    y += 162f
    if ((!row || alone) && y + 131f <= bottom) TransformCard(s, vm, left + 7f, y, cw)
    // a group of rows: the Group card, its Loop Mode
    val loop = remember(version) { if (alone) s.loopPicker() else null }
    if (loop != null && y + 143f + 87f <= bottom) {
        Card(left + 7f, y + 143f, cw, 87f, "Group")
        ChoiceRow(left + 7f, y + 183f, cw, "Loop Mode", loop.label) { looping = true }
    }
    // a path layer: its Corner Radius, Path Style and Trim cards
    val pathCards = remember(version) { if (!row) s.pathCards() else emptyList() }
    var py = y + 143f
    pathCards.forEach { card ->
        if (py + settingsCardHeight(card) <= bottom) SettingsCard(s, vm, left + 7f, py, cw, false, card, onColourWell)
        py += settingsCardHeight(card) + 12f
    }
    // a symbol layer: the Symbol card (its clip, loop and rate) and the Time card
    val symbol = remember(version) { if (!row) s.symbolCard() else null }
    if (symbol != null && y + 143f + 228f <= bottom) {
        val sy = y + 143f
        Card(left + 7f, sy, cw, 228f, "Symbol")
        ChoiceRow(left + 7f, sy + 40f, cw, "Clip", symbol.clipName) { clips = true }
        ChoiceRow(left + 7f, sy + 87f, cw, "Loop Mode", symbol.loopLabel) { symbolLooping = true }
        listOf("Use own Frame Rate" to symbol.ownRate, "Muted" to symbol.muted).forEachIndexed { k, (label, on) ->
            val ry = sy + 134f + k * 47f
            At(left + 7f + 15f, ry, 200f, 47f) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(label, 15f, rgb(t.foreground)) } }
            Switch(left + 7f + cw - 15f - 51f, ry + 8f, on) {
                if (k == 0) s.setSymbolOwnRate(!on) else s.setSymbolMuted(!on)
                vm.changed()
            }
        }
        if (sy + 240f + 103f <= bottom) {
            Card(left + 7f, sy + 240f, cw, 103f, "Time")
            NumberRow(left + 7f, sy + 280f, cw, "Time", symbol.time, symbol.timeMin, symbol.timeMax) {
                if (s.setSymbolTime(it)) vm.changed()
            }
        }
    }
    if (!row || alone || y + 134f > bottom) return
    Card(left + 7f, y, cw, 134f, "Playback")
    val tl = remember(version) { s.timeline() }
    val sel = tl.rows.firstOrNull { it.selected }?.index ?: 0u
    val onion = tl.rows.firstOrNull { it.selected }?.onionSkin == true
    listOf("Onion Skin Enabled" to onion, "Muted" to false).forEachIndexed { k, (label, on) ->
        val ry = y + 40f + k * 47f
        At(left + 7f + 15f, ry, 200f, 47f) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(label, 15f, rgb(t.foreground)) } }
        Switch(left + 7f + cw - 15f - 51f, ry + 8f, on) {
            if (k == 0) {
                s.rowAction(sel, if (onion) RowAction.DISABLE_ONION_SKIN else RowAction.ENABLE_ONION_SKIN)
                vm.changed()
            }
        }
    }
}

/**
 * A list pushed over the panel ([left], [top], [width] by [height]), the Blend Mode's or the Group
 * card's Loop Mode's ([load], for [key]): back to Properties, then the items in their groups
 * (headings in capitals), the current one lit and scrolled to; a pick ([pick], its place counted
 * through the groups) takes at once and the page stays.
 */
@Composable
private fun PickerPage(
    vm: CanvasViewModel,
    left: Float,
    top: Float,
    width: Float,
    height: Float,
    key: Any,
    load: () -> BlendPicker?,
    pick: (UInt) -> Unit,
    onBack: () -> Unit,
) {
    val t = Look.theme
    val z = remember { brushSizes() }
    val picker = remember(vm.version, key) { load() }
    if (picker == null) {
        androidx.compose.runtime.SideEffect { onBack() }
        return
    }
    val quiet = remember { MutableInteractionSource() }
    // the current mode's row brought into view as the page opens
    val heading = 40.5f
    val step = z.pickerRow + 1f
    var length = 0f
    var chosenEnd = 0f
    var n = 0u
    for (group in picker.groups) {
        if (group.title != null) length += heading
        for (item in group.items) {
            length += step
            if (picker.chosen == n) chosenEnd = length
            n++
        }
    }
    val room = height - z.editorHeader
    val scroll = rememberScrollState()
    val density = androidx.compose.ui.platform.LocalDensity.current.density
    androidx.compose.runtime.LaunchedEffect(key) {
        scroll.scrollTo(((chosenEnd - room).coerceIn(0f, (length - room).coerceAtLeast(0f)) * density).toInt())
    }
    Column(Modifier.offset(left.dp, top.dp).size(width.dp, height.dp).background(rgb(t.background2)).blockTouches()) {
        Row(
            Modifier.fillMaxWidth().height(z.editorHeader.dp).background(rgb(t.background3))
                .clickable(interactionSource = quiet, indication = null, onClick = onBack),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Canvas(Modifier.padding(start = 1.dp).size(40.dp)) { drawIcon(Icon.BACK, rgb(BLEND_BACK), rgb(t.background3)) }
            Label("Properties", z.pickerBackSize, rgb(BLEND_BACK))
        }
        Column(Modifier.verticalScroll(scroll)) {
            var index = 0u
            for (group in picker.groups) {
                group.title?.let {
                    Box(Modifier.fillMaxWidth().height(39.5.dp).padding(start = 17.dp, top = 12.dp), contentAlignment = Alignment.CenterStart) {
                        Label(it, 13.5f, rgb(BLEND_HEADING))
                    }
                    Box(Modifier.fillMaxWidth().height(1.dp).background(rgb(t.background4)))
                }
                for (item in group.items) {
                    val i = index
                    val on = picker.chosen == i
                    Box(
                        Modifier.fillMaxWidth().height(z.pickerRow.dp).background(if (on) rgb(BLEND_PICKED) else rgb(t.background3))
                            .clickable(interactionSource = quiet, indication = null) {
                                pick(i)
                                vm.changed()
                            }.padding(start = 16.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) { Label(item, z.pickerLabelSize, Color.White) }
                    Box(Modifier.fillMaxWidth().height(1.dp).background(rgb(t.background4)))
                    index++
                }
            }
        }
    }
}

/** The picker's back button, its group headings and its current mode's row. */
private const val BLEND_BACK = 0x9D9D9Du
private const val BLEND_HEADING = 0xB0B0B0u
private const val BLEND_PICKED = 0x3C4F54u
