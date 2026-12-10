package io.github.artcraftandroid.tooncraft.ui

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import io.github.artcraftandroid.tooncraft.canvas.CanvasViewModel
import io.github.artcraftandroid.tooncraft.core.DrawnAlign
import io.github.artcraftandroid.tooncraft.core.DrawnOp
import io.github.artcraftandroid.tooncraft.core.DrawnPanel
import io.github.artcraftandroid.tooncraft.core.DrawnPointer
import io.github.artcraftandroid.tooncraft.core.DrawnRect
import io.github.artcraftandroid.tooncraft.core.WebAnswer
import io.github.artcraftandroid.tooncraft.core.WebPanel
import java.io.ByteArrayInputStream
import kotlinx.coroutines.CancellationException

/*
 * The panels a plugin makes itself, floating where its panels of rows do (at the right under the
 * top bar): one it draws (its picture painted op by op in its points, touches told back), and one
 * of its own page in a WebView (every request the page makes answered by the core, messages both
 * ways). What each shows and may do is the core's (crates/core plugins/panels.rs).
 */

private val quietTaps = MutableInteractionSource()

/** A plugin's own panel's frame: its card at the right under the top bar, its title and Done, then [content]. */
@Composable
private fun OwnPanel(vm: CanvasViewModel, w: Float, width: Float, title: String, content: @Composable () -> Unit) {
    val t = Look.theme
    val left = w - width - 10f
    val top = Look.sizes.topBar + 10f
    Box(Modifier.offset(left.dp, top.dp).width(width.dp).popoverCard().blockTouches()) {
        Column(Modifier.fillMaxWidth().padding(bottom = 10.dp)) {
            Row(Modifier.fillMaxWidth().height(52.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) {
                    Text(title, color = rgb(t.foreground), fontSize = units(20f), fontFamily = Look.family, fontWeight = FontWeight.Bold, maxLines = 1)
                }
                Box(Modifier.clickable(interactionSource = quietTaps, indication = null) {
                    vm.plugins.closePanel()
                    vm.pluginsChanged()
                }) { Text("Done", color = rgb(t.accent1), fontSize = units(17f), fontFamily = Look.family) }
            }
            Box(Modifier.padding(horizontal = 10.dp)) { content() }
        }
    }
}

/** The panel a plugin draws itself, while one shows ([w] by [h]: the screen, in points). */
@Composable
fun DrawnPanelView(vm: CanvasViewModel, w: Float, h: Float) {
    val panel = remember(vm.pluginsVersion) { vm.plugins.drawnPanel() }
    DisposableEffect(panel == null) {
        onDispose { if (panel != null) vm.forgetDrawnImages() }
    }
    panel ?: return
    // as big as it asked, kept to the screen; the plugin draws for the size it shows at
    val width = panel.width.coerceAtMost(w - 40f)
    val height = panel.height.coerceAtMost(h - Look.sizes.topBar - 90f).coerceAtLeast(1f)
    OwnPanel(vm, w, width + 20f, panel.title) { DrawnPicture(vm, panel, width, height) }
}

/** A drawn panel's picture, and its touches told back. */
@Composable
private fun DrawnPicture(vm: CanvasViewModel, panel: DrawnPanel, width: Float, height: Float) {
    val measurer = rememberTextMeasurer()
    val perPoint = LocalDensity.current.density
    Canvas(
        Modifier.size(width.dp, height.dp).clipToBounds()
            .onSizeChanged { vm.plugins.drawnPanelSize(it.width / perPoint, it.height / perPoint) }
            .pointerInput(panel.plugin, panel.id) {
                // in its points; the pen's pressure only from a pen
                fun tell(pointer: DrawnPointer, change: PointerInputChange) {
                    vm.plugins.drawnPanelPointer(
                        pointer, change.position.x / density, change.position.y / density,
                        change.pressure.takeIf { change.type == PointerType.Stylus },
                    )
                }
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    tell(DrawnPointer.DOWN, down)
                    var last = down
                    try {
                        while (true) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id }
                            if (change == null) {
                                tell(DrawnPointer.CANCEL, last)
                                break
                            }
                            last = change
                            change.consume()
                            if (!change.pressed) {
                                tell(DrawnPointer.UP, change)
                                break
                            }
                            if (change.positionChanged()) tell(DrawnPointer.MOVE, change)
                        }
                    } catch (e: CancellationException) {
                        // the panel went, or a gesture took the touch
                        tell(DrawnPointer.CANCEL, last)
                        throw e
                    }
                }
            },
    ) {
        val image = { asset: String -> vm.drawnPanelImage(panel.plugin, asset) }
        // what a clip holds for: the ops after it, until the next
        var clip: DrawnRect? = null
        val held = ArrayList<DrawnOp>()
        fun flush() {
            val r = clip
            if (r == null) {
                held.forEach { paintDrawn(it, measurer, image) }
            } else {
                clipRect(r.x * density, r.y * density, (r.x + r.width) * density, (r.y + r.height) * density) {
                    held.forEach { paintDrawn(it, measurer, image) }
                }
            }
            held.clear()
        }
        for (op in panel.ops) {
            if (op is DrawnOp.Clip) {
                flush()
                clip = op.rect
            } else {
                held.add(op)
            }
        }
        flush()
    }
}

/** A drawn panel's colour, 0xRRGGBBAA. */
internal fun drawnColour(rgba: UInt): Color =
    Color((rgba shr 24).toInt() and 0xff, (rgba shr 16).toInt() and 0xff, (rgba shr 8).toInt() and 0xff, rgba.toInt() and 0xff)

/** One op of a drawn panel's picture painted, its points as this scope's dp. */
private fun DrawScope.paintDrawn(op: DrawnOp, measurer: TextMeasurer, image: (String) -> ImageBitmap?) {
    val d = density
    when (op) {
        is DrawnOp.Rect -> {
            val at = Offset(op.rect.x * d, op.rect.y * d)
            val size = Size(op.rect.width * d, op.rect.height * d)
            val corner = CornerRadius(op.radius * d)
            op.fill?.let { drawRoundRect(drawnColour(it), at, size, corner) }
            op.stroke?.let { drawRoundRect(drawnColour(it), at, size, corner, style = Stroke(op.width * d)) }
        }
        is DrawnOp.Line -> drawLine(drawnColour(op.colour), Offset(op.x1 * d, op.y1 * d), Offset(op.x2 * d, op.y2 * d), op.width * d, StrokeCap.Butt)
        is DrawnOp.Path -> {
            val path = Path()
            var i = 0
            while (i + 1 < op.points.size) {
                val x = op.points[i] * d
                val y = op.points[i + 1] * d
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
                i += 2
            }
            if (op.closed) path.close()
            op.fill?.let { drawPath(path, drawnColour(it)) }
            op.stroke?.let { drawPath(path, drawnColour(it), style = Stroke(op.width * d, join = StrokeJoin.Round)) }
        }
        is DrawnOp.Text -> {
            val laid = measurer.measure(op.text, TextStyle(color = drawnColour(op.colour), fontSize = (op.size * d).toSp()), softWrap = false, maxLines = 1)
            val width = laid.size.width.toFloat()
            val x = op.x * d - when (op.align) {
                DrawnAlign.START -> 0f
                DrawnAlign.MIDDLE -> width / 2f
                DrawnAlign.END -> width
            }
            // on its baseline at its point
            drawText(laid, topLeft = Offset(x, op.y * d - laid.firstBaseline))
        }
        is DrawnOp.Image -> image(op.asset)?.let {
            val r = op.rect
            drawImage(
                it,
                dstOffset = IntOffset((r.x * d).toInt(), (r.y * d).toInt()),
                dstSize = IntSize((r.width * d).toInt().coerceAtLeast(1), (r.height * d).toInt().coerceAtLeast(1)),
            )
        }
        is DrawnOp.Clip -> {}
    }
}

/** The panel of a plugin's own page, while one shows ([w] by [h]: the screen, in points). */
@Composable
fun WebPanelView(vm: CanvasViewModel, w: Float, h: Float) {
    val panel = remember(vm.pluginsVersion) { vm.plugins.webPanel() } ?: return
    val width = panel.width.coerceAtMost(w - 40f)
    val height = panel.height.coerceAtMost(h - Look.sizes.topBar - 90f).coerceAtLeast(1f)
    OwnPanel(vm, w, width + 20f, panel.title) {
        // a new page (another plugin's, panel or file) gets a WebView of its own, and so does a new
        // policy (the network let or taken back), the page loading again under it
        key(panel.plugin, panel.id, panel.page, panel.policy) { PanelPage(vm, panel, width, height) }
    }
}

/** The web panel's page in a WebView, its requests, navigation and messages through the core. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun PanelPage(vm: CanvasViewModel, panel: WebPanel, width: Float, height: Float) {
    val page = remember { ShownPage() }
    DisposableEffect(page) {
        val runs: (List<String>) -> Unit = { scripts -> page.view?.let { view -> scripts.forEach { view.evaluateJavascript(it, null) } } }
        vm.webPanelRuns = runs
        onDispose { if (vm.webPanelRuns === runs) vm.webPanelRuns = null }
    }
    AndroidView(
        factory = { context ->
            WebView(context).apply {
                settings.javaScriptEnabled = true
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                settings.setSupportMultipleWindows(false)
                settings.javaScriptCanOpenWindowsAutomatically = false
                settings.setGeolocationEnabled(false)
                settings.safeBrowsingEnabled = true
                addJavascriptInterface(PageBridge(vm), "CraftBridge")
                // the bridge before the page's own scripts, only on its origin
                var early = false
                if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                    WebViewCompat.addDocumentStartJavaScript(this, panel.bridge, setOf("https://${panel.originHost}"))
                    early = true
                }
                webViewClient = PanelClient(vm, panel.bridge.takeUnless { early })
                page.view = this
                loadUrl(panel.pageUrl)
            }
        },
        onRelease = { view ->
            if (page.view === view) page.view = null
            view.stopLoading()
            view.destroy()
        },
        modifier = Modifier.size(width.dp, height.dp),
    )
}

/** The WebView the page shows in, while it is there. */
private class ShownPage {
    var view: WebView? = null
}

/** `window.CraftBridge`: what the page's `craft.post` sends (on WebView's own thread). */
private class PageBridge(private val vm: CanvasViewModel) {
    @JavascriptInterface
    fun post(text: String) {
        vm.plugins.webPanelMessage(text)
    }
}

/** The web panel's page's requests answered by the core, and where it may go. */
private class PanelClient(private val vm: CanvasViewModel, private val bridge: String?) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
        when (val answer = vm.plugins.webPanelRequest(request.url.toString())) {
            is WebAnswer.Asset -> {
                val (type, charset) = answer.mime.split("; charset=").let { it[0] to it.getOrNull(1) }
                WebResourceResponse(type, charset, 200, "OK", mapOf("Content-Security-Policy" to answer.policy), ByteArrayInputStream(answer.bytes))
            }
            // the web view makes it itself, its policy holding it to the domains let
            WebAnswer.Network -> null
            WebAnswer.Missing -> empty(404, "Not Found")
            WebAnswer.Blocked -> empty(403, "Forbidden")
        }

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
        !vm.plugins.webPanelNavigates(request.url.toString())

    override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
        vm.plugins.webPanelLoading()
        // (where the bridge can't run before the page's scripts: as early as it can)
        bridge?.let { view.evaluateJavascript(it, null) }
    }

    override fun onPageFinished(view: WebView, url: String?) {
        vm.plugins.webPanelLoaded().forEach { view.evaluateJavascript(it, null) }
    }

    private fun empty(code: Int, reason: String) =
        WebResourceResponse("text/plain", "utf-8", code, reason, emptyMap(), ByteArrayInputStream(ByteArray(0)))
}
