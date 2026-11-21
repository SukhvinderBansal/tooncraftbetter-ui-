package io.github.artcraftandroid.tooncraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.EffectCard
import io.github.artcraftandroid.tooncraft.core.EffectControl
import io.github.artcraftandroid.tooncraft.core.EffectRow
import io.github.artcraftandroid.tooncraft.core.EffectRowKind
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.Session

/** The Effects card's header and its rows' height. */
private const val HEADER = 47f
private const val ROW = 40f

/** An effect's row: inset from the card's sides, its corners rounded. */
private const val ROW_INSET = 2f
private const val ROW_RADIUS = 8f

/** How tall the Effects card is with [count] effects. */
fun effectsCardHeight(count: Int): Float = HEADER + if (count == 0) 0f else ROW * count + 4f

/** An effect's badge: a round disc with a mark of its kind's group (our own marks). */
@Composable
private fun Badge(x: Float, y: Float, kind: Long) {
    val accent = rgb(Look.theme.accent1)
    val disc = rgb(Look.theme.effectDisc)
    At(x - 11f, y - 11f, 22f, 22f) {
        Canvas(Modifier.fillMaxSize()) {
            val u = density
            drawCircle(disc, 11f * u)
            when (kind) {
                101L, 128L -> {
                    drawRoundRect(accent, Offset(center.x - 4f * u, center.y - 4f * u), Size(8f * u, 8f * u), CornerRadius(1.5f * u))
                    drawRoundRect(accent.copy(alpha = 0.6f), Offset(center.x - 6.5f * u, center.y - 6.5f * u), Size(13f * u, 13f * u), CornerRadius(2f * u), style = Stroke(u))
                }
                in 100L..106L -> {
                    drawCircle(accent, 4.5f * u)
                    drawCircle(accent.copy(alpha = 0.5f), 7f * u, style = Stroke(u))
                }
                else -> drawLine(accent, Offset(center.x - 5f * u, center.y + 4f * u), Offset(center.x + 5f * u, center.y - 4f * u), 1.5f * u)
            }
        }
    }
}

/**
 * The Effects card from [y] and, under it, the selected effect's settings card: rows to select
 * (a tap), show or hide (the eye) and reorder (a long press, then drag), "+" for [onAdd]; a colour
 * well calls [onColourWell] with the point under it. Returns the bottom of what it drew.
 */
@Composable
fun EffectsCards(
    s: Session,
    vm: CanvasViewModel,
    x: Float,
    y: Float,
    w: Float,
    row: Boolean,
    onAdd: () -> Unit,
    onColourWell: (Float, Float) -> Unit,
    onLink: (EffectControl) -> Unit = {},
): Float {
    val t = Look.theme
    val version = vm.version
    val list = remember(version, row) { s.effects(row) }
    val height = effectsCardHeight(list.size)
    Box(Modifier.offset(x.dp, y.dp).size(w.dp, height.dp).background(rgb(t.card), RoundedCornerShape(10.dp)).padding(start = 15.dp, top = 13.dp)) {
        Label("Effects", 16.3f, rgb(t.cardTitle), semibold = true)
    }
    At(x + w - 45f, y + 3.5f, 40f, 40f) { IconButton(Icon.ADD, modifier = Modifier.fillMaxSize(), onClick = onAdd) }
    var dragging by remember { mutableStateOf(-1) }
    var dragY by remember { mutableFloatStateOf(0f) }
    list.forEachIndexed { i, e ->
        val ry = y + HEADER + ROW * i
        // each row a rounded strip inset from the card's sides, the selected one in the accent
        val ground = if (e.selected) t.rowSelected else t.effectRow
        val ink = rgb(inkOn(ground))
        Box(Modifier.offset((x + ROW_INSET).dp, ry.dp).size((w - 2 * ROW_INSET).dp, ROW.dp).background(rgb(ground), RoundedCornerShape(ROW_RADIUS.dp)))
        Box(
            Modifier.offset(x.dp, ry.dp).size((w - 50f).dp, ROW.dp)
                .clickable {
                    s.selectEffect(if (e.selected) null else e.id)
                    vm.changed()
                }
                .pointerInput(e.id, list.size) {
                    detectDragGesturesAfterLongPress(
                        onDragStart = { dragging = i; dragY = ry + it.y / density },
                        onDrag = { change, amount -> change.consume(); dragY += amount.y / density },
                        onDragEnd = {
                            val to = ((dragY - y - HEADER) / ROW).toInt().coerceIn(0, list.size - 1)
                            if (to != dragging && dragging >= 0) s.moveEffect(row, dragging.toUInt(), to.toUInt())
                            dragging = -1
                            vm.changed()
                        },
                        onDragCancel = { dragging = -1 },
                    )
                },
        )
        Badge(x + 26f, ry + ROW / 2f, e.kind)
        At(x + 48f, ry, w - 100f, ROW) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) {
                Label(e.name, 15f, if (e.visible) ink else ink.copy(alpha = 0.5f))
            }
        }
        At(x + w - 44f, ry + 1f, 38f, 38f) {
            RowIconButton(if (e.visible) Icon.EYE else Icon.EYE_CLOSED, ink, rgb(ground), Modifier.fillMaxSize()) {
                s.setEffectVisible(row, e.id, !e.visible)
                vm.changed()
            }
        }
    }
    if (dragging >= 0) {
        val ly = dragY.coerceIn(y + HEADER, y + height - 4f)
        Box(Modifier.offset((x + 10f).dp, (ly - 1f).dp).size((w - 20f).dp, 2.dp).background(rgb(t.accent1)))
    }
    var bottom = y + height
    val cards = remember(version, row) { s.effectCards(row) }
    cards.forEach { card -> bottom = SettingsCard(s, vm, x, bottom + 12f, w, row, card, onColourWell, onLink = onLink) }
    return bottom
}

/** The height of a card of settings rows. */
fun settingsCardHeight(card: EffectCard): Float = settingsCardHead(card) + card.rows.sumOf { it.height.toDouble() }.toFloat() + 4f

/** A card's head over its rows: none (a little space) for an untitled one, a path layer's Corner Radius. */
fun settingsCardHead(card: EffectCard): Float = if (card.title.isEmpty()) 8f else 40f

/** A card of settings rows at [x], [top], [w] wide (an effect's, or a path layer's): its title and rows. Returns its bottom. */
@Composable
fun SettingsCard(
    s: Session,
    vm: CanvasViewModel,
    x: Float,
    top: Float,
    w: Float,
    row: Boolean,
    card: EffectCard,
    onColourWell: (Float, Float) -> Unit,
    onTypeface: () -> Unit = {},
    onLink: (EffectControl) -> Unit = {},
): Float {
    val t = Look.theme
    val cardH = settingsCardHeight(card)
    Box(Modifier.offset(x.dp, top.dp).size(w.dp, cardH.dp).background(rgb(t.card), RoundedCornerShape(10.dp)).padding(start = 15.dp, top = 13.dp)) {
        Label(card.title, 16.3f, rgb(t.cardTitle), semibold = true)
    }
    var ry = top + settingsCardHead(card)
    card.rows.forEach { spec ->
        SettingRow(s, vm, x, ry, w, row, card.id, spec, onColourWell, onTypeface, onLink)
        ry += spec.height
    }
    return top + cardH
}

/** One row of an effect's settings card. */
@Composable
internal fun SettingRow(
    s: Session,
    vm: CanvasViewModel,
    x: Float,
    y: Float,
    w: Float,
    row: Boolean,
    id: ULong,
    spec: EffectRow,
    onColourWell: (Float, Float) -> Unit,
    onTypeface: () -> Unit,
    onLink: (EffectControl) -> Unit,
) {
    val t = Look.theme
    when (val k = spec.kind) {
        is EffectRowKind.Slider -> {
            At(x + 15f, y + 4f, w - 30f, 20f) {
                Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { Label(spec.label, 14f, rgb(t.label)) }
                    Label(k.text, 15f, rgb(t.foreground))
                }
            }
            val set by rememberUpdatedState { v: Float ->
                s.setEffectNumber(row, id, spec.control, k.min + v * (k.max - k.min))
                vm.changed()
            }
            At(x + 15f, y + 28f, w - 30f, 24f) {
                Canvas(
                    Modifier.fillMaxSize().pointerInput(Unit) {
                        fun at(px: Float) = (px / size.width).coerceIn(0f, 1f)
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            set(at(down.position.x))
                            drag(down.id) {
                                set(at(it.position.x))
                                it.consume()
                            }
                        }
                    },
                ) {
                    val u = density
                    val cy = size.height / 2
                    val span = (k.max - k.min).coerceAtLeast(1e-6f)
                    val px = size.width * ((k.value - k.min) / span).coerceIn(0f, 1f)
                    val from = if (k.bipolar) size.width * ((0f - k.min) / span).coerceIn(0f, 1f) else 0f
                    drawRoundRect(rgb(t.cardTrack), Offset(0f, cy - 2 * u), Size(size.width, 4 * u), CornerRadius(2 * u))
                    drawRoundRect(rgb(t.sliderFill), Offset(minOf(from, px), cy - 2 * u), Size(kotlin.math.abs(px - from), 4 * u), CornerRadius(2 * u))
                    drawCircle(rgb(t.sliderFill), 6 * u, Offset(px, cy))
                }
            }
        }
        is EffectRowKind.Toggle -> {
            CaptionRow(x, y, w, spec.label, 15f, rgb(t.foreground))
            At(x + w - 15f - 51f, y + 8f, 51f, 31f) {
                Canvas(
                    Modifier.fillMaxSize().clickable {
                        s.setEffectFlag(row, id, spec.control, !k.on)
                        vm.changed()
                    },
                ) {
                    val u = density
                    drawRoundRect(if (k.on) rgb(t.accent1) else rgb(t.toggleOff), cornerRadius = CornerRadius(15.5f * u))
                    drawCircle(Color.White, 13.5f * u, Offset(if (k.on) size.width - 15.5f * u else 15.5f * u, size.height / 2))
                }
            }
        }
        is EffectRowKind.Colour -> {
            CaptionRow(x, y, w, spec.label, 15f, rgb(t.foreground))
            val cx = x + w - 30f
            val cy = y + spec.height / 2f
            At(cx - 18f, cy - 18f, 36f, 36f) {
                Canvas(
                    Modifier.fillMaxSize().clickable {
                        if (s.editCardColour(row, id, spec.control)) onColourWell(cx, cy - 15f)
                        vm.changed()
                    },
                ) {
                    val u = density
                    val r = 15f * u
                    // a checker's halves under the colour, so its alpha shows
                    drawCircle(Color.White, r)
                    drawArc(rgb(0xC8C8C8u), 45f, 180f, true, Offset(center.x - r, center.y - r), Size(2 * r, 2 * r))
                    drawCircle(Color(k.r.coerceIn(0f, 1f), k.g.coerceIn(0f, 1f), k.b.coerceIn(0f, 1f), k.a.coerceIn(0f, 1f)), r)
                    drawCircle(rgb(t.fieldBorder), r, style = Stroke(u))
                }
            }
        }
        is EffectRowKind.Choice -> {
            var open by remember { mutableStateOf(false) }
            At(x + 15f, y, w - 30f, spec.height) {
                // the Typeface row pushes its own page (its list long, each name in its own font)
                val typeface = spec.control == EffectControl.TEXT_TYPEFACE
                Row(Modifier.fillMaxSize().clickable { if (typeface) onTypeface() else open = !open }, verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { Label(spec.label, 14f, rgb(t.label)) }
                    Label("${k.options.getOrElse(k.chosen.toInt()) { "" }} ›", 17f, rgb(t.foreground))
                }
            }
            if (open) {
                val listW = 180f
                val listX = x + w - listW - 8f
                Box(Modifier.offset(listX.dp, (y + spec.height).dp).size(listW.dp, (16f + 38f * k.options.size).dp).popoverCard())
                k.options.forEachIndexed { i, option ->
                    At(listX, y + spec.height + 8f + 38f * i, listW, 38f) {
                        Row(
                            Modifier.fillMaxSize().clickable {
                                s.chooseEffectOption(row, id, spec.control, i.toUInt())
                                open = false
                                vm.changed()
                            }.padding(start = 16.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(Modifier.size(24.dp)) { if (i.toUInt() == k.chosen) Label("✓", 16f, rgb(t.accent1)) }
                            Label(option, 16.5f, rgb(t.menuLabel))
                        }
                    }
                }
            }
        }
        is EffectRowKind.Number -> {
            CaptionRow(x, y, w, spec.label, 14f, rgb(t.label))
            var typed by remember(k.text) { mutableStateOf(k.text) }
            val fieldX = x + w - 15f - 110f
            Box(
                Modifier.offset(fieldX.dp, (y + spec.height / 2f - 16f).dp).size(110.dp, 32.dp)
                    .background(rgb(t.field), RoundedCornerShape(8.dp)).padding(horizontal = 10.dp),
                contentAlignment = Alignment.CenterEnd,
            ) {
                val commit = {
                    typed.trim().replace(',', '.').toFloatOrNull()?.let { s.setEffectNumber(row, id, spec.control, it) }
                    vm.changed()
                }
                BasicTextField(
                    typed,
                    { typed = it },
                    Modifier.fillMaxWidth(),
                    singleLine = true,
                    textStyle = TextStyle(color = rgb(t.foreground), fontSize = units(15f), fontFamily = Look.family, textAlign = androidx.compose.ui.text.style.TextAlign.End),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { commit() }),
                    cursorBrush = SolidColor(rgb(t.foreground)),
                )
            }
        }
        is EffectRowKind.Fields -> {
            // side by side as the Transform card's, each labelled inside on its left
            val n = k.fields.size.coerceAtLeast(1)
            val fieldW = (w - 23f - 11f * (n - 1)) / n
            k.fields.forEachIndexed { i, f ->
                var typed by remember(f.text) { mutableStateOf(f.text) }
                val commit = {
                    // an angle's field shows its degree sign
                    typed.trim().replace(',', '.').removeSuffix("°").toFloatOrNull()?.let { s.setEffectNumber(row, id, f.control, it) }
                    vm.changed()
                }
                Box(
                    Modifier.offset((x + 11.5f + i * (fieldW + 11f)).dp, (y + 1.5f).dp).size(fieldW.dp, 30.dp)
                        .background(rgb(t.field), RoundedCornerShape(8.dp))
                        .border(1.dp, rgb(t.fieldBorder), RoundedCornerShape(8.dp))
                        .padding(horizontal = 10.dp),
                ) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(f.label, 14f, rgb(t.label)) }
                    BasicTextField(
                        typed,
                        { typed = it },
                        Modifier.fillMaxWidth().align(Alignment.CenterEnd),
                        singleLine = true,
                        textStyle = TextStyle(color = rgb(t.foreground), fontSize = units(15f), fontFamily = Look.family, textAlign = androidx.compose.ui.text.style.TextAlign.End),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { commit() }),
                        cursorBrush = SolidColor(rgb(t.foreground)),
                    )
                }
            }
        }
        is EffectRowKind.Text -> {
            CaptionRow(x, y, w, spec.label, 14f, rgb(t.label))
            val valueX = x + w / 2f
            val valueW = w / 2f - 15f
            if (k.editable) {
                var typed by remember(k.text) { mutableStateOf(k.text) }
                val commit = {
                    if (typed != k.text) s.setEffectText(row, id, spec.control, typed)
                    vm.changed()
                }
                Box(Modifier.offset(valueX.dp, y.dp).size(valueW.dp, spec.height.dp), contentAlignment = Alignment.CenterEnd) {
                    BasicTextField(
                        typed,
                        { typed = it },
                        Modifier.fillMaxWidth().onFocusChanged { if (!it.isFocused) commit() },
                        singleLine = true,
                        textStyle = TextStyle(color = rgb(t.foreground), fontSize = units(15f), fontFamily = Look.family, textAlign = androidx.compose.ui.text.style.TextAlign.End),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { commit() }),
                        cursorBrush = SolidColor(rgb(t.foreground)),
                    )
                }
            } else {
                At(valueX, y, valueW, spec.height) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterEnd) { Label(k.text, 15f, rgb(t.foreground)) }
                }
            }
        }
        is EffectRowKind.Link -> {
            At(x + 15f, y, w - 30f, spec.height) {
                Row(Modifier.fillMaxSize().clickable { onLink(spec.control) }, verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { Label(spec.label, 14f, rgb(t.label)) }
                    Label("›", 17f, rgb(t.icon))
                }
            }
        }
        is EffectRowKind.Button -> {
            Box(
                Modifier.offset((x + 18f).dp, (y + 3f).dp).size((w - 36f).dp, (spec.height - 6f).dp)
                    .background(rgb(k.fill), RoundedCornerShape(8.dp))
                    .clickable {
                        s.pressEffectButton(row, id, spec.control)
                        vm.changed()
                    },
                contentAlignment = Alignment.Center,
            ) { Label(spec.label, 16f, rgb(k.ink), semibold = true) }
        }
    }
}

/** A row's caption at its left, centred down it. */
@Composable
private fun CaptionRow(x: Float, y: Float, w: Float, label: String, size: Float, colour: Color) {
    At(x + 15f, y, w * 0.6f, 47f) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(label, size, colour) } }
}

/**
 * The Add Effect page over the panel ([left], [top], [w] × [h]): back to Properties, the title, a
 * search field and the groups; an effect the layer can't take is greyed.
 */
@Composable
fun AddEffectPage(s: Session, vm: CanvasViewModel, left: Float, top: Float, w: Float, h: Float, row: Boolean, onClose: () -> Unit) {
    val t = Look.theme
    var search by remember { mutableStateOf("") }
    Box(Modifier.offset(left.dp, top.dp).size(w.dp, h.dp).background(rgb(t.background1)).blockTouches())
    At(left + 8f, top + 8f, 130f, 34f) {
        Box(Modifier.fillMaxSize().clickable(onClick = onClose), contentAlignment = Alignment.CenterStart) {
            Label("‹ Properties", 17f, rgb(t.secondaryLabel))
        }
    }
    At(left + 15f, top + 50f, w - 30f, 40f) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) {
            androidx.compose.material3.Text("Effects", color = rgb(t.foreground), fontSize = units(34f), fontFamily = Look.family, fontWeight = FontWeight.Bold, maxLines = 1)
        }
    }
    Box(Modifier.offset((left + 30f).dp, (top + 98f).dp).size((w - 60f).dp, 36.dp).background(rgb(t.search), RoundedCornerShape(10.dp)))
    At(left + 30f, top + 98f, 36f, 36f) { Canvas(Modifier.fillMaxSize()) { drawIcon(Icon.SEARCH, rgb(t.secondaryLabel), rgb(t.search)) } }
    At(left + 66f, top + 98f, w - 104f, 36f) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) {
            BasicTextField(
                search,
                { search = it },
                Modifier.fillMaxWidth(),
                singleLine = true,
                textStyle = TextStyle(color = rgb(t.foreground), fontSize = units(16f), fontFamily = Look.family),
                cursorBrush = SolidColor(rgb(t.foreground)),
            )
        }
    }
    val groups = remember(vm.version, row) { s.effectGroups(row) }
    val wanted = search.trim().lowercase()
    var y = top + 148f
    for (group in groups) {
        val items = group.items.filter { wanted.isEmpty() || it.name.lowercase().contains(wanted) }
        if (items.isEmpty()) continue
        if (y + 30f > top + h) return
        Box(Modifier.offset(left.dp, y.dp).size(w.dp, 30.dp).background(rgb(t.row)))
        At(left + 12f, y + 5f, 20f, 20f) { Canvas(Modifier.fillMaxSize()) { drawIcon(Icon.FOLDER_FRONT, rgb(t.accent1), rgb(t.row)) } }
        At(left + 40f, y, w - 50f, 30f) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label(group.title, 15f, rgb(t.foreground), semibold = true) } }
        y += 30f
        for (item in items) {
            if (y + 40f > top + h) return
            val itemY = y
            Box(
                Modifier.offset(left.dp, itemY.dp).size(w.dp, 40.dp).clickable(enabled = item.available) {
                    if (s.addEffect(row, item.kind)) onClose()
                    vm.changed()
                },
            )
            Badge(left + 26f, itemY + 20f, item.kind)
            At(left + 48f, itemY, w - 60f, 40f) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) {
                    Label(item.name, 17.5f, if (item.available) rgb(t.foreground) else rgb(t.foreground).copy(alpha = 0.35f))
                }
            }
            y += 40f
        }
    }
}
