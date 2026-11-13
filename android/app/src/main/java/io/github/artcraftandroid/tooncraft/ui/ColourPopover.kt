package io.github.artcraftandroid.tooncraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.hsvRgb

private val TABS = listOf("Classic", "Wheel", "Values", "Pick", "Palettes")

/** Calls [onAt] with the touch's place (0..1 across and down) while the box is dragged. */
private fun Modifier.dragAt(onAt: (Float, Float) -> Unit): Modifier = pointerInput(Unit) {
    fun send(o: Offset) = onAt((o.x / size.width).coerceIn(0f, 1f), (o.y / size.height).coerceIn(0f, 1f))
    awaitEachGesture {
        val down = awaitFirstDown()
        send(down.position)
        drag(down.id) {
            send(it.position)
            it.consume()
        }
    }
}

/**
 * The colour popover, 400 by 718, left of the right bar, its arrow pointing at the colour button
 * whose middle is ([anchorX], [anchorY]): the swatches, the Classic picker, the recent colours,
 * the palette's slots and the tab bar.
 */
@Composable
fun ColourPopover(s: Session, vm: CanvasViewModel, h: Float, anchorX: Float, anchorY: Float, onClose: () -> Unit) {
    val t = Look.theme
    val c = remember(vm.version) { s.colourState() }
    val state by rememberUpdatedState(c)
    val w = 400f
    val ht = 718f
    val left = anchorX - 25f - 24f - w
    val top = (anchorY - 15.5f).coerceIn(10f, (h - ht - 10f).coerceAtLeast(10f))
    val source = remember { MutableInteractionSource() }
    Box(Modifier.fillMaxSize().clickable(interactionSource = source, indication = null, onClick = onClose))
    Box(Modifier.offset(left.dp, top.dp).size(w.dp, ht.dp).popoverCard().blockTouches())
    At(left + w - 1f, anchorY - 13f, 13f, 26f) {
        Canvas(Modifier.fillMaxSize()) {
            drawPath(Path().apply {
                moveTo(0f, 0f)
                lineTo(size.width, size.height / 2)
                lineTo(0f, size.height)
                close()
            }, rgb(t.background3))
        }
    }
    // the grabber
    Box(Modifier.offset((left + 180f).dp, (top + 6.5f).dp).size(40.dp, 6.dp).background(rgb(0x4C4C4Cu), RoundedCornerShape(3.dp)))
    // the swatches: the secondary behind (a tap swaps them), the primary in front with a white ring
    At(left + 36f, top + 10.5f, 40f, 40f) {
        Canvas(Modifier.fillMaxSize().clickable {
            s.swapColours()
            vm.changed()
        }) {
            drawCircle(rgb(c.secondary))
            drawCircle(Color(0xFF555555), style = Stroke(density))
        }
    }
    At(left + 10f, top + 10.5f, 40f, 40f) {
        Canvas(Modifier.fillMaxSize()) {
            drawCircle(rgb(c.primary))
            drawCircle(Color.White, style = Stroke(2 * density))
        }
    }
    // Classic: the saturation and brightness square
    At(left + 10f, top + 64.5f, 380f, 316f) {
        Canvas(Modifier.fillMaxSize().dragAt { x, y ->
            s.setColourHsv(state.hue, x, 1f - y)
            vm.changed()
        }) {
            drawRect(Brush.horizontalGradient(listOf(Color.White, rgb(hsvRgb(c.hue, 1f, 1f)))))
            drawRect(Brush.verticalGradient(listOf(Color.Transparent, Color.Black)))
            val k = Offset(size.width * c.saturation, size.height * (1f - c.brightness))
            drawCircle(Color.Black.copy(alpha = 0.35f), 6.5f * density, k, style = Stroke(2.5f * density))
            drawCircle(Color.White, 6.5f * density, k, style = Stroke(1.5f * density))
        }
    }
    // the hue bar
    At(left + 10f, top + 395.5f, 380f, 20f) {
        Canvas(Modifier.fillMaxSize().dragAt { x, _ ->
            val r = 10f / 380f
            s.setColourHsv(((x - r) / (1f - 2 * r)).coerceIn(0f, 1f) * 360f, state.saturation, state.brightness)
            vm.changed()
        }) {
            val stops = (0..12).map { rgb(hsvRgb(it * 30f, 1f, 1f)) }
            drawRoundRect(Brush.horizontalGradient(stops, startX = size.height / 2, endX = size.width - size.height / 2), cornerRadius = CornerRadius(size.height / 2))
            val x = size.height / 2 + (size.width - size.height) * (c.hue / 360f)
            drawCircle(rgb(hsvRgb(c.hue, 1f, 1f)), 11f * density, Offset(x, size.height / 2))
            drawCircle(Color.White, 11f * density, Offset(x, size.height / 2), style = Stroke(2f * density))
        }
    }
    val grey = rgb(0x9D9D9Du)
    At(left + 10f, top + 427.5f, 200f, 20f) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label("Recent", 15f, grey) } }
    Box(Modifier.offset((left + 10f).dp, (top + 464.5f).dp).size(380.dp, 36.dp).background(rgb(0x373737u), RoundedCornerShape(3.dp)))
    c.recent.take(10).forEachIndexed { i, colour ->
        Box(
            Modifier.offset((left + 10f + i * 38f).dp, (top + 464.5f).dp).size(38.dp, 36.dp).background(rgb(colour)).clickable {
                s.setColour(colour)
                vm.changed()
            },
        )
    }
    At(left + 10f, top + 510.5f, 200f, 20f) { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Label("Palette", 15f, grey) } }
    At(left + 10f, top + 540f, 380f, 114f) {
        Canvas(Modifier.fillMaxSize()) {
            val cell = 38f * density
            for (row in 0 until 3) for (col in 0 until 10) {
                drawRect(rgb(0x333333u), Offset(col * cell + 0.5f * density, row * cell + 0.5f * density), Size(cell - density, cell - density))
            }
        }
    }
    // the tab bar
    TABS.forEachIndexed { i, label ->
        val colour = if (i == 0) rgb(0xDADADAu) else rgb(0x8A8A8Au)
        At(left + i * 80f, top + ht - 50f, 80f, 50f) {
            // Pick takes up the pipette and closes the popover, so the canvas can be tapped
            val tap = if (i == 3) Modifier.clickable {
                s.tapTool(io.github.artcraftandroid.tooncraft.core.Tool.PIPETTE)
                vm.changed()
                onClose()
            } else Modifier
            Box(Modifier.fillMaxSize().then(tap)) {
                Canvas(Modifier.fillMaxSize()) {
                    val u = density
                    drawRoundRect(colour, Offset(size.width / 2 - 8 * u, size.height / 2 - 15 * u), Size(16 * u, 16 * u), CornerRadius(3 * u))
                }
                Box(Modifier.fillMaxSize().offset(y = 13.dp), contentAlignment = Alignment.Center) { Label(label, 11.4f, colour) }
            }
        }
    }
}
