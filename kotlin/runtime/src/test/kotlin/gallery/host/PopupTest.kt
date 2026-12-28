package gallery.host

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.roundToIntRect
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.Popup
import gallery.Embed
import gallery.wire.Layout
import gallery.wire.Size
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

private var shown: IntRect? = null

@Composable
private fun Shown(side: Int) = Box(
    Modifier
        .onGloballyPositioned { shown = it.boundsInRoot().roundToIntRect() }
        .size(side.dp)
        .background(Color.Red),
)

@Embed("popup")
@Composable
fun Popping() = Box(Modifier.size(50.dp)) { Popup(offset = IntOffset(30, 30)) { Shown(10) } }

@Embed("dialog")
@Composable
fun Asking() = Dialog(onDismissRequest = {}) { Shown(20) }

// A menu is one: a popup that scrolls.
@Embed("menu")
@Composable
fun Choosing() = Box(Modifier.size(20.dp)) {
    Popup { Column(Modifier.verticalScroll(rememberScrollState())) { Shown(10) } }
}

@Embed("popup-past-the-edge")
@Composable
fun PoppingOut() = Box(Modifier.size(50.dp)) { Popup(offset = IntOffset(45, 45)) { Shown(10) } }

// As many columns as there is width for,
// which throws where there is none.
@Composable
private fun Columns() = BoxWithConstraints {
    LazyVerticalGrid(GridCells.Fixed((maxWidth / 10.dp).toInt())) { item { Shown(10) } }
}

@Embed("popup-of-columns")
@Composable
fun PoppingColumns() = Box(Modifier.size(50.dp)) { Popup { Columns() } }

@Embed("dialog-of-columns")
@Composable
fun AskingColumns() = Dialog(onDismissRequest = {}) { Columns() }

// The rows of a long list that were composed.
private val rows = mutableSetOf<Int>()

@Composable
private fun Rows() = LazyColumn {
    items(10_000) {
        rows += it
        Shown(10)
    }
}

@Embed("popup-of-rows")
@Composable
fun PoppingRows() = Box(Modifier.size(50.dp)) { Popup { Rows() } }

@Embed("dialog-of-rows")
@Composable
fun AskingRows() = Dialog(onDismissRequest = {}) { Rows() }

class PopupTest {
    private val embeds = embedsBeside(this)

    // What a still shows: the last of four frames,
    // with animations at their end.
    private fun still(embed: String, fit: Boolean): Pair<Layout, ByteArray> {
        shown = null
        val moment = moment(animates = false).copy(fit = fit)
        return Stage(embeds.getValue(embed), moment) {}.use { stage ->
            (1..4).map { stage.compose(moment).let { it to stage.painted(it) } }.last()
        }
    }

    @Test
    fun `a popup is where its anchor has it`() {
        for (fit in listOf(true, false)) {
            assertNull(still("popup", fit).first.wakes, "fit = $fit comes to rest")
            assertEquals(IntRect(IntOffset(30, 30), IntSize(10, 10)), shown, "fit = $fit")
        }
    }

    @Test
    fun `a popup past the edge of a stage that fits is pushed back in`() {
        still("popup-past-the-edge", fit = true)
        assertEquals(IntRect(IntOffset(40, 40), IntSize(10, 10)), shown)
    }

    @Test
    fun `a dialog is in the middle of a stage with a size`() {
        assertNull(still("dialog", fit = false).first.wakes)
        assertEquals(IntRect(IntOffset(40, 40), IntSize(20, 20)), shown)
    }

    @Test
    fun `a stage that fits a dialog alone comes to nothing, and to rest`() {
        val (layout, _) = still("dialog", fit = true)
        assertEquals(Size(0u, 0u), layout.size)
        assertNull(layout.wakes)
    }

    @Test
    fun `a menu can be open from the first frame`() {
        for (fit in listOf(true, false)) {
            still("menu", fit)
            assertEquals(IntRect(IntOffset.Zero, IntSize(10, 10)), shown, "fit = $fit")
        }
    }

    @Test
    fun `each has room to lay out in before the content comes to any`() {
        for (embed in listOf("popup-of-columns", "dialog-of-columns")) {
            still(embed, fit = true)
            assertNotNull(shown, embed)
        }
    }

    @Test
    fun `a long list in either has no more rows than a window would show`() {
        // As wide as it is tall where neighbours have filled the row.
        for (width in listOf(100u, 32_768u)) {
            val tall = moment().copy(room = Size(width, 32_768u))
            for (embed in listOf("popup-of-rows", "dialog-of-rows")) {
                rows.clear()
                Stage(embeds.getValue(embed), tall) {}.use { it.compose(tall) }
                assertTrue(rows.size in 1..210, "$embed, $width wide, composed ${rows.size}")
            }
        }
    }

    @Test
    fun `each is painted where it is placed`() {
        val red = byteArrayOf(-1, 0, 0, -1)
        // A dialog alone has no pixels on a stage that fits it.
        val fitted = embeds.keys.filterNot { it.startsWith("dialog") }
        for ((embed, fit) in embeds.keys.map { it to false } + fitted.map { it to true }) {
            val (layout, pixels) = still(embed, fit)
            val (x, y) = checkNotNull(shown).center
            val at = 4 * (y * layout.size.width.toInt() + x)
            assertContentEquals(red, pixels.copyOfRange(at, at + 4), "$embed, fit = $fit")
        }
    }
}
