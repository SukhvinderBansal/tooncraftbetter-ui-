package io.github.artcraftandroid.tooncraft.canvas

import android.annotation.SuppressLint
import android.content.Context
import android.util.Log
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import io.github.artcraftandroid.tooncraft.core.Phase
import io.github.artcraftandroid.tooncraft.core.PointerKind
import io.github.artcraftandroid.tooncraft.core.SessionException

/**
 * The canvas: a surface the core's renderer draws into on its own thread, and the pointers as the
 * system gives them, handed to the core as they come. What they mean (a stroke, a gesture, a tap
 * to undo) is the core's to decide.
 */
@SuppressLint("ViewConstructor")
class CanvasSurfaceView(context: Context, private val vm: CanvasViewModel) : SurfaceView(context), SurfaceHolder.Callback {
    private var attached = false

    init {
        holder.addCallback(this)
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val s = vm.session
        if (attached) {
            s.resizeWindow(width.toUInt(), height.toUInt())
            return
        }
        val id = NativeWindows.acquire(holder.surface)
        if (id == 0L) {
            Log.e(TAG, "no native window for the surface")
            return
        }
        try {
            s.attachWindow(id.toULong(), width.toUInt(), height.toUInt())
            attached = true
        } catch (e: SessionException) {
            NativeWindows.release(id)
            Log.e(TAG, "attaching the window", e)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        vm.session.detachWindow()
        attached = false
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                if (e.actionMasked == MotionEvent.ACTION_DOWN) requestUnbufferedDispatch(e)
                send(e, e.actionIndex, Phase.DOWN)
            }
            MotionEvent.ACTION_MOVE -> for (i in 0 until e.pointerCount) {
                // the samples gathered since the last event first, for smooth strokes
                for (h in 0 until e.historySize) {
                    val pen = kind(e, i) == PointerKind.PEN
                    vm.session.pointerNow(
                        e.getPointerId(i).toULong(), Phase.MOVE, kind(e, i),
                        e.getHistoricalX(i, h), e.getHistoricalY(i, h), e.getHistoricalPressure(i, h),
                        e.getHistoricalTouchMajor(i, h) / 2f,
                        if (pen) e.getHistoricalAxisValue(MotionEvent.AXIS_TILT, i, h) else 0f,
                        if (pen) e.getHistoricalOrientation(i, h) else 0f,
                    )
                }
                send(e, i, Phase.MOVE)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> send(e, e.actionIndex, Phase.UP)
            MotionEvent.ACTION_CANCEL -> for (i in 0 until e.pointerCount) send(e, i, Phase.CANCEL)
            else -> return false
        }
        // the bars show what a stroke or tap changed once it ends (undo, the drawing's thumbnail)
        if (e.actionMasked != MotionEvent.ACTION_MOVE) vm.changed() else vm.moved()
        return true
    }

    private fun send(e: MotionEvent, i: Int, phase: Phase) {
        // a pen's tilt from upright and the way it leans (radians); a finger's oval says nothing of that
        val pen = kind(e, i) == PointerKind.PEN
        vm.session.pointerNow(
            e.getPointerId(i).toULong(), phase, kind(e, i), e.getX(i), e.getY(i), e.getPressure(i), e.getTouchMajor(i) / 2f,
            if (pen) e.getAxisValue(MotionEvent.AXIS_TILT, i) else 0f,
            if (pen) e.getOrientation(i) else 0f,
        )
    }

    private fun kind(e: MotionEvent, i: Int): PointerKind = when (e.getToolType(i)) {
        MotionEvent.TOOL_TYPE_STYLUS, MotionEvent.TOOL_TYPE_ERASER -> PointerKind.PEN
        MotionEvent.TOOL_TYPE_MOUSE -> PointerKind.MOUSE
        else -> PointerKind.TOUCH
    }

    private companion object {
        const val TAG = "ToonCraft"
    }
}
