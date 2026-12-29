package gallery.host

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import gallery.wire.Canvas
import gallery.wire.Moment
import gallery.wire.Size
import gallery.wire.Target
import org.jetbrains.skia.Data

private const val SIDE = 64

// The pixels of what nobody sees, drawn to have
// Compose and Skia load what any composable needs.
internal fun warmUp(): ByteArray {
    val room = Size(SIDE.toUInt(), SIDE.toUInt())
    val moment =
        Moment(
            stage = 0u,
            embed = "",
            args = emptyList(),
            pointers = emptyList(),
            keys = emptyList(),
            room = room,
            fit = false,
            scale = 1f,
            seconds = 0.0,
            animates = true,
        )
    val here = object {}.javaClass.enclosingClass
    val unseen = here.declaredMethods.single { it.name == "Unseen" }
    return Stage(Embedded("", unseen, emptyList()), moment) {}.use { stage ->
        stage.compose(moment)
        Data.makeUninitialized(SIDE * SIDE * Int.SIZE_BYTES).use {
            stage.paint(Canvas(0u, room, Target.Memory), it.writableData())
            it.bytes
        }
    }
}

// Of Compose's `ui` alone: a catalog need not have a library over it.
@Composable
private fun Unseen() {
    val measurer = rememberTextMeasurer()
    val drawn = Modifier.graphicsLayer().drawBehind {
        drawRect(Color.White)
        drawText(measurer, "Kotlin")
    }
    Layout(drawn) { _, given -> layout(given.maxWidth, given.maxHeight) {} }
}
