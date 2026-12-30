@file:OptIn(ExperimentalComposeUiApi::class, InternalComposeUiApi::class)

package gallery.host

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.foundation.VerticalScrollbar
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollbarAdapter
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.Clipboard
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.UriHandler
import androidx.compose.ui.platform.awtClipboard
import androidx.compose.ui.platform.registerSkikoComposeImplementation
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.viewmodel.compose.viewModel
import gallery.Embed
import gallery.wire.Arg
import gallery.wire.Canvas
import gallery.wire.Cursor
import gallery.wire.Event
import gallery.wire.Focus
import gallery.wire.Keyed
import gallery.wire.Layout
import gallery.wire.Moment
import gallery.wire.Pointed
import gallery.wire.Size
import gallery.wire.Spot
import gallery.wire.Target
import gallery.wire.Value
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.runBlocking
import org.jetbrains.skia.Data
import java.awt.datatransfer.StringSelection
import java.lang.ref.WeakReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertIs
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.fail
import java.awt.Cursor as JavaCursor

private val seen = mutableListOf<Any>()

@Embed("turning")
@Composable
fun Turning() {
    val spec = infiniteRepeatable<Float>(tween(1_000))
    val turn by rememberInfiniteTransition().animateFloat(0f, 360f, spec)
    seen += turn
}

@Embed("cleaning")
@Composable
fun Cleaning() = LaunchedEffect(Unit) {
    try {
        awaitCancellation()
    } finally {
        seen += "cleaned"
    }
}

@Embed("pressed")
@Composable
fun Pressed(onClick: () -> Unit) = Box(Modifier.size(40.dp).clickable(onClick = onClick))

@Embed("following")
@Composable
fun Following() {
    val links = LocalUriHandler.current
    seen += links
    Box(Modifier.size(40.dp).clickable { links.openUri("https://example.com") })
}

// Compose sets a popup up apart from what opened it.
@Embed("following-in-a-popup")
@Composable
fun FollowingInAPopup() = Box(Modifier.size(40.dp)) { Popup { Following() } }

@Composable
private fun LinkTo(address: String) =
    BasicText(buildAnnotatedString { withLink(LinkAnnotation.Url(address)) { append("a link") } })

@Embed("linked")
@Composable
fun Linked() = LinkTo("https://example.com/text")

@Embed("linked-to-no-address")
@Composable
fun LinkedToNoAddress() = LinkTo("example.com/x")

@Embed("linked-with-a-handler")
@Composable
fun LinkedWithAHandler() {
    val own =
        object : UriHandler {
            override fun openUri(uri: String) {
                seen += uri
            }
        }
    CompositionLocalProvider(LocalUriHandler provides own) { Linked() }
}

private var icon by mutableStateOf(PointerIcon.Default)

@Embed("pointed-at")
@Composable
fun PointedAt() = Box(Modifier.size(40.dp).padding(10.dp).pointerHoverIcon(icon))

@Embed("pointed-at-in-a-popup")
@Composable
fun PointedAtInAPopup() = Box(Modifier.size(40.dp)) { Popup { PointedAt() } }

@Embed("selectable")
@Composable
fun Selectable() {
    seen += LocalClipboard.current
    SelectionContainer { BasicText("Ada Lovelace") }
}

@Embed("scrollable")
@Composable
fun Scrollable() = Row(Modifier.size(100.dp)) {
    val state = rememberLazyListState()
    seen += state
    LazyColumn(Modifier.weight(1f), state) { items(100) { Box(Modifier.size(20.dp)) } }
    VerticalScrollbar(rememberScrollbarAdapter(state), Modifier.fillMaxHeight())
}

class Modelled(val handle: SavedStateHandle) : ViewModel()

@Embed("modelled")
@Composable
fun Modelling() {
    seen += viewModel { Modelled(createSavedStateHandle()) }
}

@Embed("owned")
@Composable
fun Owned() {
    seen += LocalLifecycleOwner.current
}

private fun Modifier.height(read: () -> Int) = layout { content, room ->
    val placed = content.measure(room)
    layout(20, read()) { placed.place(0, 0) }
}

@Embed("changed-by-drawing")
@Composable
fun ChangedByDrawing() {
    var height by remember { mutableStateOf(20) }
    Box(Modifier.height { height }.size(20.dp).drawBehind { height = 30 })
}

@Embed("changed-by-effect")
@Composable
fun ChangedByEffect(grown: Boolean) {
    var height by remember { mutableStateOf(20) }
    LaunchedEffect(grown) { height = if (grown) 30 else 20 }
    Box(Modifier.height { height }.size(20.dp))
}

@Embed("changed-by-layout")
@Composable
fun ChangedByLayout(grown: Boolean) {
    var inner by remember { mutableStateOf(10) }
    var outer by remember { mutableStateOf(20) }
    LaunchedEffect(grown) { inner = if (grown) 15 else 10 }
    Box {
        Box(Modifier.onPlaced { seen += it.positionInRoot() }.height { outer }.size(20.dp))
        Box(Modifier.onSizeChanged { outer = it.height * 2 }.height { inner }.size(10.dp))
    }
}

@Embed("animated-size")
@Composable
fun AnimatedSize(grown: Boolean) =
    Box(Modifier.animateContentSize().size(20.dp, if (grown) 30.dp else 20.dp))

@Embed("animated-visibility")
@Composable
fun AnimatedVisible(grown: Boolean) = Column {
    Box(Modifier.size(20.dp))
    AnimatedVisibility(grown, enter = expandVertically()) { Box(Modifier.size(20.dp, 10.dp)) }
}

@Embed("half")
@Composable
fun Half() = BoxWithConstraints {
    seen += constraints.maxWidth
    Box(Modifier.onSizeChanged { seen += it }.fillMaxWidth(0.5f).size(10.dp))
}

// Narrower than its window where that is wide,
// and as wide as it where not.
@Embed("adapting")
@Composable
fun Adapting() {
    val window = LocalWindowInfo.current
    seen += window.containerSize to window.containerDpSize
    val wide = window.containerDpSize.width >= 80.dp
    Box((if (wide) Modifier.width(50.dp) else Modifier.fillMaxWidth()).size(10.dp))
}

// Keeps how it was last measured
// and places itself by that, as a text field does.
@Embed("measured")
@Composable
fun Measured() {
    var last by remember { mutableStateOf<Constraints?>(null) }
    Box(
        Modifier
            .layout { content, room ->
                last = room
                val placed = content.measure(room)
                layout(placed.width, placed.height) { if (last != null) placed.place(0, 0) }
            }
            .size(20.dp),
    )
}

// A frame of a stage that Compose is ready to draw.
internal fun moment(
    seconds: Double = 0.0,
    args: List<Arg> = emptyList(),
    pointers: List<Pointed> = emptyList(),
    keys: List<Keyed> = emptyList(),
    animates: Boolean = true,
): Moment {
    registerSkikoComposeImplementation()
    return Moment(
        stage = 0u,
        embed = "",
        args = args,
        pointers = pointers,
        keys = keys,
        room = Size(100u, 100u),
        fit = true,
        scale = 1f,
        seconds = seconds,
        animates = animates,
    )
}

// The composables at the top of the file `test` is in.
internal fun embedsBeside(test: Any): Map<String, Embedded> =
    embedsIn(Class.forName("${test.javaClass.name}Kt")).associateBy { it.id }

// What it draws of `layout`, four bytes to a pixel.
// gallery has none drawn that is empty.
internal fun Stage.painted(layout: Layout): ByteArray {
    val (width, height) = layout.size
    if (width * height == 0u) return ByteArray(0)
    val memory = Data.makeUninitialized((width * height * 4u).toInt())
    paint(Canvas(0u, layout.size, Target.Memory), memory.writableData())
    return memory.bytes
}

internal fun assertGone(held: WeakReference<*>) {
    // Asking for a collection is only a hint.
    repeat(50) {
        if (held.get() == null) return
        System.gc()
        Thread.sleep(20)
    }
    fail("something still holds ${held.get()}")
}

class StageTest {
    private val embeds = embedsBeside(this)
    private var woken = 0

    init {
        seen.clear()
    }

    private fun stage(embed: String, first: Moment = moment()) =
        Stage(embeds.getValue(embed), first) { woken += 1 }

    private fun grown(grown: Boolean, seconds: Double = 0.0) =
        moment(seconds, args = listOf(Arg("grown", Value.Flag(grown))))

    @Test
    fun `an endless animation goes on once animations are on again`() {
        stage("turning", moment(animates = false)).use { stage ->
            repeat(3) { stage.compose(moment(it * 0.1, animates = false)) }
            val still = seen.last()
            repeat(5) { stage.compose(moment(1.0 + it * 0.1)) }
            assertNotEquals(still, seen.last())
        }
    }

    @Test
    fun `an effect cleans up when its stage goes away`() {
        stage("cleaning").use { it.compose(moment()) }
        assertEquals(listOf<Any>("cleaned"), seen)
    }

    @Test
    fun `a closed stage is let go`() {
        // Made in a call of its own, as this one's frame would hold it.
        fun closed(): WeakReference<Stage> {
            val stage = stage("cleaning")
            stage.use { it.compose(moment()) }
            return WeakReference(stage)
        }
        assertGone(closed())
    }

    @Test
    fun `a cancelled press is no click, and the next one is`() {
        val spot = Spot(5f, 5f)
        fun Stage.after(vararg pointers: Pointed): List<Event> {
            val layout = compose(moment(pointers = pointers.toList()))
            return layout.events + compose(moment()).events
        }
        stage("pressed").use { stage ->
            val lost = stage.after(Pointed.Down(spot))
            val cancelled = stage.after(Pointed.Cancel, Pointed.Up(spot))
            assertEquals(emptyList(), lost + cancelled)
            val clicked = stage.after(Pointed.Down(spot), Pointed.Up(spot))
            assertEquals(listOf(Event("onClick", emptyList<Value>())), clicked)
        }
    }

    @Test
    fun `a link is gallery's to open, in a popup too`() {
        val spot = Spot(5f, 5f)
        val click = moment(pointers = listOf(Pointed.Down(spot), Pointed.Up(spot)))
        for (embed in listOf("following", "following-in-a-popup")) {
            stage(embed).use { stage ->
                stage.compose(moment())
                assertEquals(listOf("https://example.com"), stage.compose(click).links, embed)
                assertEquals(emptyList(), stage.compose(moment()).links, "$embed, once")
            }
        }
    }

    @Test
    fun `a link in a text is followed unless the composable does so itself`() {
        val spot = Spot(5f, 5f)
        val click = moment(pointers = listOf(Pointed.Down(spot), Pointed.Up(spot)))
        fun followed(embed: String) = stage(embed).use { stage ->
            stage.compose(moment())
            stage.compose(click).links
        }
        assertEquals(listOf("https://example.com/text"), followed("linked"))
        assertEquals(emptyList(), followed("linked-to-no-address"))
        assertEquals(emptyList(), followed("linked-with-a-handler"))
        assertEquals(listOf<Any>("https://example.com/text"), seen)
    }

    @Test
    fun `an address without a scheme is refused, and what follows one is the browser's to judge`() {
        val hosts = listOf("example.com/x", "example.com:8080/x", "localhost:3000/x")
        val files = listOf("/etc/hosts", "C:/x", "readme", "")
        val whole =
            listOf(
                "https://example.com/?q=two words|100%",
                "HTTPS://example.com",
                "mailto:ada@example.com",
                "ms-settings:display",
                "tel:112",
            )
        stage("following").use { stage ->
            stage.compose(moment())
            val links = seen.last() as UriHandler
            for (address in hosts + files) {
                assertFailsWith<IllegalArgumentException>(address) { links.openUri(address) }
            }
            whole.forEach(links::openUri)
            assertEquals(whole, stage.compose(moment()).links)
        }
    }

    @Test
    fun `a link followed between frames asks for one`() {
        stage("following").use { stage ->
            stage.compose(moment())
            woken = 0
            (seen.last() as UriHandler).openUri("https://example.com/late")
            assertEquals(1, woken)
            assertEquals(listOf("https://example.com/late"), stage.compose(moment()).links)
        }
    }

    @Test
    fun `a copy is of the text a drag selected`() {
        stage("selectable").use { stage ->
            fun copied() = stage.compose(moment(keys = listOf(Keyed.Copy))).copied
            assertNull(copied(), "nothing is selected")
            val (start, end) = Spot(1f, 5f) to Spot(99f, 5f)
            val drag =
                listOf(
                    Pointed.Move(start),
                    Pointed.Down(start),
                    Pointed.Move(end),
                    Pointed.Up(end),
                )
            val dragged = drag.map { stage.compose(moment(pointers = listOf(it))) }
            assertEquals(List(4) { null }, dragged.map { it.copied }, "nothing asked for it")
            assertEquals<Focus>(Focus.Whole, dragged.last().focus)
            assertEquals("Ada Lovelace", copied())
            assertNull(stage.compose(moment()).copied, "once")
        }
    }

    @Test
    fun `a scrollbar drags its list to the end`() {
        stage("scrollable").use { stage ->
            fun after(vararg pointers: Pointed) =
                stage.compose(moment(pointers = pointers.toList()))
            after()
            val list = seen.last() as LazyListState
            val (top, bottom) = Spot(96f, 2f) to Spot(96f, 98f)
            after(Pointed.Move(top), Pointed.Down(top))
            after(Pointed.Move(bottom))
            after(Pointed.Up(bottom))
            assertEquals(95, list.firstVisibleItemIndex)
        }
    }

    @Test
    fun `what a composable copies between frames asks for one`() {
        stage("selectable").use { stage ->
            stage.compose(moment())
            woken = 0
            val clipboard = seen.last() as Clipboard
            runBlocking { clipboard.setClipEntry(ClipEntry(StringSelection("Ada"))) }
            assertNull(runBlocking { clipboard.getClipEntry() }, "it is the user's to read")
            val own = assertNotNull(clipboard.awtClipboard, "one of the stage's, not the system's")
            assertNull(own.getContents(null))
            assertEquals(1, woken)
            assertEquals("Ada", stage.compose(moment()).copied)
        }
    }

    @Test
    fun `the cursor is that of what the pointer is over, in a popup too`() {
        fun Stage.cursor(vararg pointers: Pointed) =
            compose(moment(pointers = pointers.toList())).cursor
        for (embed in listOf("pointed-at", "pointed-at-in-a-popup")) {
            icon = PointerIcon.Hand
            stage(embed).use { stage ->
                assertEquals(Cursor.Arrow, stage.cursor(), "$embed, unpointed")
                assertEquals(Cursor.Hand, stage.cursor(Pointed.Move(Spot(20f, 20f))), embed)
                assertEquals(Cursor.Hand, stage.cursor(), "$embed, at rest")
                assertEquals(Cursor.Arrow, stage.cursor(Pointed.Move(Spot(5f, 5f))), "$embed, off")
                stage.cursor(Pointed.Move(Spot(20f, 20f)))
                assertEquals(Cursor.Arrow, stage.cursor(Pointed.Leave), "$embed, left")
            }
        }
    }

    @Test
    fun `every cursor Java has a name for is told by it, and others as an arrow`() {
        // In the order of Java's numbers for them.
        val named =
            listOf(
                Cursor.Arrow,
                Cursor.Crosshair,
                Cursor.Caret,
                Cursor.Wait,
                Cursor.SouthWest,
                Cursor.SouthEast,
                Cursor.NorthWest,
                Cursor.NorthEast,
                Cursor.North,
                Cursor.South,
                Cursor.West,
                Cursor.East,
                Cursor.Hand,
                Cursor.Move,
            )
        stage("pointed-at").use { stage ->
            stage.compose(moment(pointers = listOf(Pointed.Move(Spot(20f, 20f)))))
            fun told(shown: PointerIcon): Cursor {
                icon = shown
                Snapshot.sendApplyNotifications()
                return stage.compose(moment()).cursor
            }
            assertEquals(named, named.indices.map { told(PointerIcon(JavaCursor(it))) })
            assertEquals(Cursor.Arrow, told(object : PointerIcon {}))
        }
    }

    @Test
    fun `a view model can take a saved state handle`() {
        stage("modelled").use { it.compose(moment()) }
        assertIs<Modelled>(seen.last())
    }

    @Test
    fun `each stage has an owner of its own, for as long as it is there`() {
        fun state() = (seen.last() as LifecycleOwner).lifecycle.currentState
        repeat(2) {
            stage("owned").use { stage ->
                stage.compose(moment())
                assertEquals(Lifecycle.State.RESUMED, state())
            }
            assertEquals(Lifecycle.State.DESTROYED, state())
        }
        assertEquals(2, seen.distinct().size)
    }

    @Test
    fun `a stage comes to rest around what keeps how it was measured`() {
        stage("measured").use { assertNull(it.compose(moment()).wakes) }
    }

    @Test
    fun `content is measured in the stage's room, not in the size it came to`() {
        val layout = stage("half").use { it.compose(moment()) }
        assertEquals(Size(50u, 10u), layout.size)
        assertEquals(listOf<Any>(100, IntSize(50, 10)), seen)
    }

    @Test
    fun `the room is a composable's window from the first frame, whatever it comes to`() {
        for (fit in listOf(true, false)) {
            seen.clear()
            val moment = moment().copy(fit = fit)
            val wakes = stage("adapting", moment).use { stage ->
                (1..3).map { stage.compose(moment).wakes }
            }
            assertNull(wakes.last(), "fit = $fit comes to rest")
            val room = IntSize(100, 100) to DpSize(100.dp, 100.dp)
            assertEquals(setOf<Any>(room), seen.toSet(), "fit = $fit")
        }
    }

    @Test
    fun `a window is told in the pixels and the points of its scale`() {
        val moment = moment().copy(scale = 2f)
        stage("adapting", moment).use { it.compose(moment) }
        assertEquals<Any>(IntSize(100, 100) to DpSize(50.dp, 50.dp), seen.last())
    }

    @Test
    fun `a new scale, room or fit is laid out in the same frame`() {
        val first = moment()
        val moments =
            listOf(
                first,
                first.copy(scale = 2f),
                first.copy(room = Size(60u, 100u)),
                first.copy(fit = false),
                first,
            )
        val sizes = stage("half").use { stage -> moments.map { stage.compose(it).size } }
        val (whole, fitted) = Size(100u, 100u) to Size(50u, 10u)
        assertEquals(listOf(fitted, Size(50u, 20u), Size(30u, 10u), whole, fitted), sizes)
    }

    // Its height before it is `grown`,
    // and in each frame of the second after.
    private fun growing(embed: String): List<Int> = stage(embed, grown(false)).use { stage ->
        val layouts = listOf(stage.compose(grown(false))) +
            (1..60).map { stage.compose(grown(true, it / 60.0)) }
        assertNull(layouts.last().wakes, "$embed comes to rest")
        layouts.map { it.size.height.toInt() }
    }

    @Test
    fun `what an effect changes is laid out in the same frame`() {
        assertEquals(listOf(20, 30), growing("changed-by-effect").take(2))
    }

    @Test
    fun `a stage follows its content through changes made while laying out`() {
        val heights = growing("changed-by-layout")
        assertEquals(20 to 30, heights.first() to heights.last())
    }

    @Test
    fun `content that grows as it is drawn is not moved by it`() {
        stage("changed-by-layout", grown(false)).use { stage ->
            for (moment in listOf(grown(false), grown(true))) stage.painted(stage.compose(moment))
        }
        assertEquals(setOf<Any>(Offset.Zero), seen.toSet())
    }

    @Test
    fun `a stage grows with an animation of its content's size`() {
        for (embed in listOf("animated-size", "animated-visibility")) {
            val heights = growing(embed)
            assertEquals(20 to 30, heights.first() to heights.last(), embed)
            assertEquals(heights.sorted(), heights, embed)
            assertNotEquals(listOf(20, 30), heights.distinct(), "$embed grows in steps")
        }
    }

    @Test
    fun `what changes as it is drawn is laid out again`() {
        stage("changed-by-drawing").use { stage ->
            val first = stage.compose(moment())
            assertEquals(20u, first.size.height)
            stage.painted(first)
            assertNotEquals(0, woken, "it asks for the frame that shows it")
            assertEquals(30u, stage.compose(moment()).size.height)
        }
    }
}
