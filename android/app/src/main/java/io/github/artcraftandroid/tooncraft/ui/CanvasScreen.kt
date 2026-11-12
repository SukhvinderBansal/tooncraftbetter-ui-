package io.github.artcraftandroid.tooncraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import io.github.artcraftandroid.tooncraft.core.Session

/** Around the canvas (a placeholder until the reference is measured). */
private val Surround = Color(0xFF1C1C1E)

/** A new canvas's paper (a placeholder until the reference is measured). */
private val Paper = Color.White

/** The canvas screen: the surround, and the canvas where the core's [session] places it. */
@Composable
fun CanvasScreen(session: Session) {
    Canvas(Modifier.fillMaxSize().background(Surround)) {
        val p = session.placementIn(size.width, size.height)
        drawRect(Paper, topLeft = Offset(p.x, p.y), size = Size(p.width, p.height))
    }
}
