package io.github.artcraftandroid.tooncraft.ui

import android.content.res.AssetManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.tooncraft.core.ChromeSizes
import io.github.artcraftandroid.tooncraft.core.Icon
import io.github.artcraftandroid.tooncraft.core.IconShape
import io.github.artcraftandroid.tooncraft.core.ProjectsColours
import io.github.artcraftandroid.tooncraft.core.Session
import io.github.artcraftandroid.tooncraft.core.Theme
import io.github.artcraftandroid.tooncraft.core.chromeSizes
import io.github.artcraftandroid.tooncraft.core.iconShapes
import io.github.artcraftandroid.tooncraft.core.projectsColoursFor
import io.github.artcraftandroid.tooncraft.core.themeFor

/**
 * The core's sizes, read once; the colours of the theme Settings picks, as Compose state, so what
 * reads them in composition or in a draw is drawn again when the theme changes; the interface font.
 */
object Look {
    var theme: Theme by mutableStateOf(themeFor(false))
        private set

    /** The projects screen's, the New Project sheet's and the Library's colours in that theme. */
    var projects: ProjectsColours by mutableStateOf(projectsColoursFor(false))
        private set

    val sizes: ChromeSizes = chromeSizes()

    /** Settings' Theme is Light, as the session last said. */
    var light = false
        private set

    /** Takes Settings' Theme from [session]: every colour read from now on is that theme's. */
    fun follow(session: Session) {
        val now = session.lightTheme()
        if (now != light) {
            light = now
            theme = themeFor(now)
            projects = projectsColoursFor(now)
        }
    }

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

/**
 * Text and marks on a row whose ground is [under]: the selected row's in the selected foreground
 * (white on the light theme's accent), others in the foreground.
 */
fun inkOn(under: UInt): UInt = Look.theme.let { if (under == it.rowSelected) it.selectedForeground else it.foreground }

/** A row's icon button (its eye): [icon] in [colour] over the row's ground [under]. */
@Composable
fun RowIconButton(icon: Icon, colour: Color, under: Color, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val source = remember { MutableInteractionSource() }
    Canvas(modifier.clickable(interactionSource = source, indication = null, onClick = onClick)) {
        drawIcon(icon, colour, under)
    }
}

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

/**
 * The scrolling window round a control: whether it has more than it shows, and how to scroll it by
 * a number of units (positive up). A slider hands it a drag that goes up or down.
 */
class PanelScroll(val canScroll: Boolean, val scroll: (Float) -> Unit)

/** The scrolling window the controls drawn now sit in, if any. */
val LocalPanelScroll = staticCompositionLocalOf<PanelScroll?> { null }

/**
 * A window at [x], [y], [w] × [h] onto [content], which is placed in screen units as if the window
 * weren't there: only the part inside shows and takes presses. With [onScroll], a drag up or down
 * in it that its controls don't take scrolls (the units moved, positive up); [canScroll] says
 * whether it has more than it shows (its sliders then leave a drag up or down to it).
 */
@Composable
fun Window(x: Float, y: Float, w: Float, h: Float, onScroll: ((Float) -> Unit)? = null, canScroll: Boolean = true, content: @Composable () -> Unit) {
    var m = Modifier.offset(x.dp, y.dp).size(w.coerceAtLeast(0f).dp, h.coerceAtLeast(0f).dp).clipToBounds()
    val latest by rememberUpdatedState(onScroll)
    if (onScroll != null) {
        m = m.pointerInput(Unit) {
            detectVerticalDragGestures { change, dy ->
                change.consume()
                latest?.invoke(-dy / density)
            }
        }
    }
    val panel = remember(canScroll, onScroll != null) { if (onScroll != null) PanelScroll(canScroll) { d -> latest?.invoke(d) } else null }
    Box(m) {
        Box(Modifier.wrapContentSize(Alignment.TopStart, unbounded = true).offset((-x).dp, (-y).dp)) {
            CompositionLocalProvider(LocalPanelScroll provides panel) { content() }
        }
    }
}

/**
 * A square button with an icon, a highlight behind it when [on] (in [lit]: the theme's highlight
 * unless given, the loop button's own); [onLongClick] for a long press.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun IconButton(
    icon: Icon,
    on: Boolean = false,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    lit: UInt = Look.theme.highlight,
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
                rgb(lit),
                topLeft = Offset(center.x - side / 2, center.y - side / 2),
                size = Size(side, side),
                cornerRadius = CornerRadius(Look.sizes.highlightRadius * density),
            )
        }
        val colour = when {
            !enabled -> rgb(t.disabled)
            on -> rgb(t.selectedForeground)
            else -> rgb(t.icon)
        }
        drawIcon(icon, colour, rgb(if (on) lit else t.background2))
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

/** A segmented control's label: medium, the size the core gives every segmented control. */
@Composable
fun SegmentLabel(text: String, colour: Color) {
    Text(text, color = colour, fontSize = units(Look.sizes.segmentLabel), fontFamily = Look.family, fontWeight = FontWeight.Medium, maxLines = 1)
}
