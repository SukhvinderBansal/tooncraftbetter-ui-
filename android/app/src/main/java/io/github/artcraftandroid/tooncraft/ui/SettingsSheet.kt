package io.github.artcraftandroid.tooncraft.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.FillControl
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.RowKind
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.SettingsRow

/** Measured on the reference. */
private object SettingsLook {
    val label = rgb(0xB5B5B5u)
    val card = rgb(0x2D2D2Du)
    val track = rgb(0x636363u)
    val toggleOff = rgb(0x454545u)
    val separator = rgb(0x3A3A3Au)
    val tabOff = rgb(0x898989u)
    val tabChip = rgb(0x59828Cu)
    val pickerSelected = rgb(0x3C4F54u)
    val back = rgb(0x9D9D9Du)
    const val SHEET_TOP = 54f
    const val TABS_TOP = 65f
    const val TAB_ROW = 50f
    const val CARD_X = 221f
    const val CARD_RIGHT_GAP = 7.5f
    const val CARD_TOP = 11f
    const val INSET = 11f
    const val TITLE_Y = 25f
    const val ROWS_Y = 43.5f
    const val ROW = 47f
    const val SLIDER_ROW = 63f
    const val SEGMENT_ROW = 77f
    const val PICKER_ROW = 43f
}

private fun rowHeight(kind: RowKind): Float = when (kind) {
    is RowKind.Slider -> SettingsLook.SLIDER_ROW
    is RowKind.Segments -> SettingsLook.SEGMENT_ROW
    else -> SettingsLook.ROW
}

/** Text in the interface font, sized in interface units. */
@Composable
private fun S(text: String, size: Float, colour: Color, weight: FontWeight = FontWeight.Normal, align: TextAlign = TextAlign.Start, modifier: Modifier = Modifier) {
    Text(text, modifier, color = colour, fontSize = units(size), fontFamily = Look.family, fontWeight = weight, textAlign = align, maxLines = 1)
}

/**
 * The settings sheet as the fill tool's More opens it: Settings on its Tools tab at the Fill
 * section (the only part made so far). Pulled down by its header (or Back), it closes. What each
 * row shows and does is the core's.
 */
@Composable
fun FillSettingsSheet(s: Session, vm: CanvasViewModel, w: Float, h: Float, onClose: () -> Unit) {
    val t = Look.theme
    val k = SettingsLook
    var pull by remember { mutableFloatStateOf(0f) }
    var picker by remember { mutableStateOf<FillControl?>(null) }
    BackHandler { if (picker != null) picker = null else onClose() }
    val top = k.SHEET_TOP + pull.coerceAtLeast(0f)
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.59f)).blockTouches())
    Box(
        Modifier.offset(0.dp, top.dp).size(w.dp, (h - top).coerceAtLeast(0f).dp)
            .background(rgb(t.background3), RoundedCornerShape(topStart = 10.dp, topEnd = 10.dp)).blockTouches(),
    )
    // the header: pulled down far enough, the sheet closes
    Box(
        Modifier.offset(0.dp, top.dp).size(w.dp, 60.dp).pointerInput(Unit) {
            detectVerticalDragGestures(
                onDragEnd = { if (pull > 80f) onClose() else pull = 0f },
                onDragCancel = { pull = 0f },
            ) { change, dy ->
                change.consume()
                pull += dy / density
            }
        },
    )
    Box(Modifier.offset(20.dp, (top + 32.5f - 22f).dp).size(300.dp, 44.dp), contentAlignment = Alignment.CenterStart) {
        S("Settings", 34f, rgb(t.foreground), FontWeight.Bold)
    }
    val tabs = listOf("General", "Tools", "Import", "Appearance", "Gestures", "Keyboard", "Backup", "Info")
    tabs.forEachIndexed { i, name ->
        val y = top + k.TABS_TOP + i * k.TAB_ROW
        val on = i == 1
        if (on) {
            Box(Modifier.offset(19.dp, y.dp).size(176.dp, k.TAB_ROW.dp).background(k.tabChip, RoundedCornerShape(8.dp)))
            At(44f - 20f, y + k.TAB_ROW / 2f - 20f, 40f, 40f) {
                Canvas(Modifier.fillMaxSize()) { drawIcon(Icon.FILL, rgb(t.foreground), k.tabChip) }
            }
        }
        Box(Modifier.offset(74.5f.dp, y.dp).size(140.dp, k.TAB_ROW.dp), contentAlignment = Alignment.CenterStart) {
            S(name, 19f, if (on) rgb(t.foreground) else k.tabOff, FontWeight.SemiBold)
        }
    }
    val cardW = w - k.CARD_X - k.CARD_RIGHT_GAP
    val contentTop = top + k.CARD_TOP
    val contentH = (h - contentTop).coerceAtLeast(0f)
    val shown = picker
    if (shown != null) {
        FillPicker(s, vm, shown, k.CARD_X, contentTop, cardW) { picker = null }
        return
    }
    val sections = remember(vm.version) { s.fillSettingsSections() }
    Box(Modifier.offset(k.CARD_X.dp, contentTop.dp).size(cardW.dp, contentH.dp)) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
            Column(Modifier.fillMaxWidth().background(k.card, RoundedCornerShape(10.dp)).padding(bottom = 3.5f.dp)) {
                sections.forEachIndexed { n, section ->
                    // the line above a section (the card's top, less a little, for the first)
                    Box(Modifier.fillMaxWidth().height((if (n == 0) k.ROWS_Y - 6f else k.ROWS_Y).dp)) {
                        if (n > 0) Box(Modifier.padding(horizontal = k.INSET.dp).fillMaxWidth().height(1.dp).background(k.separator))
                        Box(Modifier.offset(k.INSET.dp, ((if (n == 0) k.TITLE_Y - 6f else k.TITLE_Y) - 12f).dp).height(24.dp), contentAlignment = Alignment.CenterStart) {
                            S(section.title, 17f, k.label, FontWeight.SemiBold)
                        }
                    }
                    section.rows.forEach { row -> SettingsRowView(s, vm, row) { picker = it } }
                }
            }
        }
    }
}

/** One row of the Fill section. */
@Composable
private fun SettingsRowView(s: Session, vm: CanvasViewModel, row: SettingsRow, onPicker: (FillControl) -> Unit) {
    val t = Look.theme
    val k = SettingsLook
    val inset = k.INSET
    val rowModifier = Modifier.fillMaxWidth().height(rowHeight(row.kind).dp)
    when (val kind = row.kind) {
        is RowKind.Slider -> {
            val control by rememberUpdatedState(row.control)
            var dragging by remember { mutableStateOf(false) }
            Box(rowModifier) {
                Box(Modifier.fillMaxWidth().height(44.dp).padding(horizontal = inset.dp), contentAlignment = Alignment.CenterStart) {
                    S(row.label, 14f, k.label)
                    S(kind.text, 14f, k.label, align = TextAlign.End, modifier = Modifier.fillMaxWidth())
                }
                Canvas(
                    Modifier.fillMaxSize().pointerInput(Unit) {
                        val x0 = inset * density
                        fun at(x: Float) = ((x - x0) / (size.width - 2 * x0).coerceAtLeast(1f)).coerceIn(0f, 1f)
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            dragging = true
                            s.setFillSlider(control, at(down.position.x))
                            vm.changed()
                            drag(down.id) {
                                s.setFillSlider(control, at(it.position.x))
                                vm.changed()
                                it.consume()
                            }
                            dragging = false
                        }
                    },
                ) {
                    val u = density
                    val x0 = inset * u
                    val x1 = size.width - inset * u
                    val y = 43.5f * u
                    val x = x0 + (x1 - x0) * kind.position.coerceIn(0f, 1f)
                    drawRoundRect(k.track, Offset(x0, y - 2 * u), Size(x1 - x0, 4 * u), CornerRadius(2 * u))
                    drawRoundRect(rgb(t.foreground), Offset(x0, y - 2 * u), Size(x - x0, 4 * u), CornerRadius(2 * u))
                    drawCircle(Color.White, (if (dragging) 15f else 6f) * u, Offset(x, y))
                }
            }
        }
        is RowKind.Toggle -> Row(
            rowModifier.clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {
                s.setFillToggle(row.control, !kind.on)
                vm.changed()
            }.padding(horizontal = inset.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f)) { S(row.label, 14f, k.label) }
            Canvas(Modifier.size(51.dp, 31.dp)) {
                drawRoundRect(if (kind.on) rgb(t.accent1) else k.toggleOff, cornerRadius = CornerRadius(size.height / 2))
                val x = if (kind.on) size.width - size.height / 2 else size.height / 2
                drawCircle(Color.White, 13.5f * density, Offset(x, size.height / 2))
            }
        }
        is RowKind.Choice -> Row(
            rowModifier.clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { onPicker(row.control) }
                .padding(start = inset.dp, end = (inset - 5f).dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f)) { S(row.label, 14f, k.label) }
            S(kind.value, 16.1f, rgb(t.foreground))
            Canvas(Modifier.size(25.dp)) { drawIcon(Icon.CHEVRON, rgb(t.foreground), k.card) }
        }
        is RowKind.Segments -> Column(rowModifier.padding(horizontal = inset.dp)) {
            Box(Modifier.height(31.dp), contentAlignment = Alignment.CenterStart) { S(row.label, 14f, k.label) }
            Row(Modifier.fillMaxWidth().height(32.dp).background(rgb(0x383838u), RoundedCornerShape(8.dp)).padding(2.dp)) {
                kind.labels.forEachIndexed { i, label ->
                    val on = i.toUInt() == kind.chosen
                    Box(
                        Modifier.weight(1f).fillMaxHeight().background(if (on) rgb(0x737373u) else Color.Transparent, RoundedCornerShape(6.dp))
                            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {
                                s.setFillSegment(row.control, i.toUInt())
                                vm.changed()
                            },
                        contentAlignment = Alignment.Center,
                    ) { S(label, 13.3f, Color.White) }
                }
            }
        }
        else -> {}
    }
}

/** A choice row's list pushed over the section: a way back, then its items. */
@Composable
private fun FillPicker(s: Session, vm: CanvasViewModel, control: FillControl, left: Float, top: Float, width: Float, onBack: () -> Unit) {
    val t = Look.theme
    val k = SettingsLook
    val choices = remember(vm.version, control) { s.fillChoices(control) }
    Row(
        Modifier.offset(left.dp, top.dp).size(120.dp, 44.dp)
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = onBack),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Canvas(Modifier.size(24.dp, 40.dp)) { drawIcon(Icon.BACK, k.back, rgb(t.background3)) }
        S("Tools", 17f, k.back)
    }
    choices.items.forEachIndexed { i, item ->
        val y = top + 44f + i * (k.PICKER_ROW + 1f)
        val on = choices.chosen == i.toUInt()
        Box(
            Modifier.offset(left.dp, y.dp).size(width.dp, k.PICKER_ROW.dp).background(if (on) k.pickerSelected else rgb(t.background3))
                .clickable {
                    s.chooseFill(control, i.toUInt())
                    vm.changed()
                    onBack()
                },
            contentAlignment = Alignment.CenterStart,
        ) { Box(Modifier.padding(start = 16.dp)) { S(item, 16f, Color.White) } }
        Box(Modifier.offset(left.dp, (y + k.PICKER_ROW).dp).size(width.dp, 1.dp).background(rgb(t.background4)))
    }
}
