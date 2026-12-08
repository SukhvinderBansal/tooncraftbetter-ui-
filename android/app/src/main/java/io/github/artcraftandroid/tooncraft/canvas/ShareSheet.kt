package io.github.artcraftandroid.tooncraft.canvas

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import android.net.Uri
import android.os.Parcelable
import io.github.artcraftandroid.tooncraft.MainActivity

/**
 * The system's share sheet for what the app hands out (an export, project files, brushes, a
 * palette): never with the app itself among its targets. The app takes such files in, so a file
 * shared to it came back as a copy among its own (a project duplicated in place of a movie saved)
 * rather than going anywhere.
 */
internal object ShareSheet {
    /** The share sheet for [send], [chosen] told of the target picked (if given). */
    fun of(context: Context, send: Intent, chosen: IntentSender? = null): Intent =
        Intent.createChooser(send, null, chosen)
            .putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, arrayOf<Parcelable>(ComponentName(context, MainActivity::class.java)))

    /**
     * Whether [uri] is a file the app itself handed out (through its own file provider): shared
     * back to it from a share sheet that kept it among the targets, it isn't taken in again.
     */
    fun handedOut(context: Context, uri: Uri): Boolean = handedOut(uri.authority, context.packageName)

    /** Whether a file's [authority] is the file provider of the app [packageName] (see the manifest's). */
    fun handedOut(authority: String?, packageName: String): Boolean = authority == "$packageName.files"
}
