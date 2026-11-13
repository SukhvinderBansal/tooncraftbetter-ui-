package io.github.artcraftandroid.tooncraft.ui

import android.content.res.AssetManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.core.ChromeSizes
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.IconShape
import io.github.artcraftandroid.tooncraft.core.Theme
import io.github.artcraftandroid.tooncraft.core.chromeSizes
import io.github.artcraftandroid.tooncraft.core.iconShapes
import io.github.artcraftandroid.tooncraft.core.theme

/** The core's theme and sizes, read once, and the interface font. */
object Look {
    val theme: Theme = theme()
    val sizes: ChromeSizes = chromeSizes()

    /** Inter (regular, medium, semibold, bold), from the app's assets; the system's until loaded. */
    var family: FontFamily = FontFamily.Default
        private set

    fun loadFonts(assets: AssetManager) {
        family = FontFamily(
            Font("fonts/Inter-Regular.ttf", assets, FontWeight.Normal),
            Font("fonts/Inter-Medium.ttf", assets, FontWeight.Medium),
            Font("fonts/Inter-SemiBold.ttf", assets, FontWeight.SemiBold),
            Font("fonts/Inter-Bold.ttf", assets, FontWeight.Bold),
        )
    }

    private val shapes = HashMap<Icon, List<IconShape>>()

    fun shapes(icon: Icon): List<IconShape> = shapes.getOrPut(icon) { iconShapes(icon) }
}

/** A `0xRRGGBB` colour from the core. */
fun rgb(hex: UInt): Color = Color(0xFF000000.toInt() or hex.toInt())

/** Text sized in interface units (dp), not scaled by the system's font size. */
@Composable
fun units(size: Float): TextUnit = with(LocalDensity.current) { size.dp.toSp() }

/** Draws the core's `icon` centred in this scope, in [colour], its cut-out parts in [under]. */
fun DrawScope.drawIcon(icon: Icon, colour: Color, under: Color = rgb(Look.theme.background2)) {
    val s = minOf(size.width, size.height) / 50f
    val o = Offset(center.x - 25f * s, center.y - 25f * s)
    fun path(points: List<Float>): Path = Path().apply {
        for (k in 0 until points.size / 2) {
            val x = o.x + points[2 * k] * s
            val y = o.y + points[2 * k + 1] * s
            if (k == 0) moveTo(x, y) else lineTo(x, y)
        }
    }
    for (shape in Look.shapes(icon)) {
        when (shape) {
            is IconShape.Fill -> drawPath(path(shape.points).apply { close() }, colour.copy(alpha = colour.alpha * shape.alpha))
            is IconShape.Line -> drawPath(
                path(shape.points),
                if (shape.cut) under else colour,
                style = Stroke(width = shape.width * s, cap = StrokeCap.Butt, join = StrokeJoin.Round),
            )
            is IconShape.Disc -> drawCircle(
                if (shape.cut) under else colour,
                radius = shape.radius * s,
                center = Offset(o.x + shape.x * s, o.y + shape.y * s),
            )
        }
    }
}

/** Places [content] at ([x], [y]) sized [w] by [h], interface units. */
@Composable
fun At(x: Float, y: Float, w: Float, h: Float, content: @Composable () -> Unit) {
    Box(Modifier.offset(x.dp, y.dp).size(w.dp, h.dp), contentAlignment = Alignment.Center) { content() }
}

/** A square button with an icon, a highlight behind it when [on]; [onLongClick] for a long press. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun IconButton(
    icon: Icon,
    on: Boolean = false,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    val t = Look.theme
    val source = remember { MutableInteractionSource() }
    val press = modifier.combinedClickable(
        enabled = enabled,
        interactionSource = source,
        indication = null,
        onLongClick = onLongClick,
        onClick = onClick,
    )
    Canvas(press) {
        if (on) {
            val inset = (Look.sizes.button - Look.sizes.highlight) / 2f * density
            val side = minOf(size.width, size.height) - 2 * inset
            drawRoundRect(
                rgb(t.accent3),
                topLeft = Offset(center.x - side / 2, center.y - side / 2),
                size = Size(side, side),
                cornerRadius = CornerRadius(Look.sizes.highlightRadius * density),
            )
        }
        val colour = when {
            !enabled -> rgb(t.disabled)
            on -> rgb(t.foreground)
            else -> rgb(t.icon)
        }
        drawIcon(icon, colour, rgb(if (on) t.accent3 else t.background2))
    }
}

/** A label in the bars' look. */
@Composable
fun Label(text: String, size: Float, colour: Color, semibold: Boolean = false) {
    Text(
        text,
        color = colour,
        fontSize = units(size),
        fontFamily = Look.family,
        fontWeight = if (semibold) FontWeight.SemiBold else FontWeight.Normal,
        maxLines = 1,
    )
}
