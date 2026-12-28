@file:OptIn(ExperimentalComposeUiApi::class, InternalComposeUiApi::class)

package gallery.host

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.currentComposer
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerButtons
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.Clipboard
import androidx.compose.ui.platform.DefaultArchitectureComponentsOwner
import androidx.compose.ui.platform.FrameRecomposer
import androidx.compose.ui.platform.LocalFontFamilyResolver
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.PlatformContext
import androidx.compose.ui.platform.UriHandler
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.platform.asAwtTransferable
import androidx.compose.ui.scene.CanvasLayersComposeScene
import androidx.compose.ui.scene.ComposeScene
import androidx.compose.ui.scene.PointerEventResult
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.toSize
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.enableSavedStateHandles
import gallery.wire.Canvas
import gallery.wire.Cursor
import gallery.wire.Event
import gallery.wire.Layout
import gallery.wire.Moment
import gallery.wire.Pointed
import gallery.wire.Size
import gallery.wire.Spot
import kotlinx.coroutines.CoroutineExceptionHandler
import java.awt.datatransfer.DataFlavor
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicReference
import androidx.compose.ui.layout.Layout as ComposeLayout
import java.awt.Cursor as JavaCursor

private const val NANOS_PER_SECOND = 1e9
internal const val NANOS_PER_MILLI = 1_000_000L
private const val WINDOW_HEIGHT = 2_048
private val onMac = System.getProperty("os.name").startsWith("Mac")

// What a scroll comes back as when nothing
// under the pointer took it.
private val untaken =
    setOf(PointerEventResult(), PointerEventResult(dispatchedToAPointerInputModifier = true))

// One composable on one stage: its composition,
// and the state it keeps from frame to frame.
internal class Stage(private val embed: Embedded, first: Moment, private val wake: () -> Unit) :
    AutoCloseable {
    private val events = ConcurrentLinkedQueue<Event>()
    private val listeners = embed.listeners(::tell)
    private var args = first.args
    private var bound by mutableStateOf(embed.bind(first.args, listeners))

    // What an effect or a recomposition threw,
    // which reaches no caller of ours.
    @Volatile
    private var thrown: Throwable? = null

    // The thread drawing this stage, while one is:
    // what happens on it needs no other frame.
    @Volatile
    private var drawing: Thread? = Thread.currentThread()

    // A state Compose observes: an endless animation
    // that is off waits for it to change.
    private var animates by mutableStateOf(first.animates)
    private val motion =
        object : MotionDurationScale {
            override val scaleFactor
                get() = if (animates) 1f else 0f
        }
    private val dispatcher = FrameDispatcher(first.nanos(), ::wakeUnlessDrawing)
    private val failing = CoroutineExceptionHandler { _, e -> thrown = thrown ?: e }
    private val recomposer = FrameRecomposer(dispatcher + motion + failing, ::wakeUnlessDrawing)

    // Without one, every stage would find the same `ViewModel`s.
    private val owner = DefaultArchitectureComponentsOwner(enforceMainThread = false)

    // The room the content has, whether the stage
    // is to fit it, and what it came to.
    private var room by mutableStateOf(first.space())
    private var fit by mutableStateOf(first.fit)
    private var wanted by mutableStateOf(IntSize.Zero)
    private val size
        get() = if (fit) wanted else room

    // What Compose lays out in. While the content comes to nothing,
    // as it does before it is measured, as wide as the room:
    // a popup is measured in this,
    // and a lazy grid throws at a width of 0.
    //
    // But as tall as a window, where a stage that fits has room
    // for the tallest texture: a lazy list would fill that with rows.
    private val bounds
        get() =
            size.takeIf { it.width > 0 && it.height > 0 } ?: IntSize(room.width, WINDOW_HEIGHT)

    // The window as the content is told of it.
    private val around = Window { room }

    // The window as Compose places popups and dialogs in it.
    private val within = Window { bounds }

    // Links are gallery's to open: Compose would ask
    // the desktop, and a headless JVM throws at that.
    private val links = ConcurrentLinkedQueue<String>()
    private val opener =
        object : UriHandler {
            override fun openUri(uri: String) {
                // What egui's opener can't parse, it opens as a file:
                // `example.com/x` would be one in this directory.
                // Compose's links ignore this exception alone.
                require(uri.hasScheme()) { "the link `$uri` has no scheme, such as `https:`" }
                links += uri
                wakeUnlessDrawing()
            }
        }

    // And so is what goes on the clipboard,
    // as a headless JVM has none.
    private val copied = AtomicReference<String>()
    private val clipboard =
        object : Clipboard by PlatformContext.Empty().clipboard {
            override suspend fun setClipEntry(clipEntry: ClipEntry?) {
                copied.set(clipEntry?.text() ?: return)
                wakeUnlessDrawing()
            }
        }
    private var cursor = Cursor.Arrow
    private val platform =
        object : PlatformContext.Empty() {
            override val architectureComponentsOwner = owner
            override val windowInfo = within
            override val uriHandler = opener
            override val clipboard = this@Stage.clipboard

            override fun setPointerIcon(pointerIcon: PointerIcon) {
                cursor = pointerIcon.named()
                wakeUnlessDrawing()
            }
        }
    private val scene: ComposeScene =
        CanvasLayersComposeScene(
            recomposer,
            Density(first.scale),
            platformContext = platform,
            invalidateLayout = ::wakeUnlessDrawing,
            invalidateDraw = ::wakeUnlessDrawing,
        )

    private var down = false
    private var last = Spot(0f, 0f)

    init {
        try {
            inFrame {
                // What a `ViewModel` needs to take a `SavedStateHandle`;
                // it throws once the owner has started.
                owner.enableSavedStateHandles()
                owner.setLifecycleState(Lifecycle.State.RESUMED)
                scene.setContent {
                    Fonts.register(LocalFontFamilyResolver.current)
                    // Told of the room and measured in it,
                    // not in the size it came to:
                    // `fillMaxWidth(0.5f)` would halve that again,
                    // and what adapts to its window
                    // could go back and forth without end.
                    CompositionLocalProvider(LocalWindowInfo provides around) {
                        ComposeLayout({ embed.invoke(currentComposer, bound) }) { content, given ->
                            measure(content, given)
                        }
                    }
                }
            }
        } catch (thrown: Throwable) {
            runCatching(::close).onFailure(thrown::addSuppressed)
            throw thrown
        }
    }

    fun compose(moment: Moment): Layout = inFrame {
        if (args != moment.args) {
            bound = embed.bind(moment.args, listeners)
            args = moment.args
        }
        if (scene.density.density != moment.scale) scene.density = Density(moment.scale)
        room = moment.space()
        fit = moment.fit
        animates = moment.animates
        val nanos = moment.nanos()
        advance(nanos)
        layOut()
        var scrolled = false
        for (pointer in moment.pointers) scrolled = send(pointer, nanos) || scrolled
        if (moment.copies) copy()
        if (moment.copies || moment.pointers.isNotEmpty()) {
            advance(nanos)
            layOut()
        }
        dispatcher.runUntil(nanos)
        if (scene.hasPendingMeasureOrLayout) {
            // What an effect changed shows in this frame.
            layOut()
            dispatcher.runUntil(nanos)
        }
        rethrow()
        val waits = dispatcher.untilNext()?.let { it / NANOS_PER_SECOND }
        Layout(
            size = Size(size.width.toUInt(), size.height.toUInt()),
            callbacks = embed.callbacks,
            events = generateSequence(events::poll).toList(),
            links = generateSequence(links::poll).toList(),
            copied = copied.getAndSet(null),
            cursor = cursor,
            stale = scene.hasPendingDraw,
            scrolled = scrolled,
            wakes = if (isBehind()) 0.0 else waits,
        )
    }

    fun paint(canvas: Canvas, memory: Long) = inFrame {
        Skia.paint(canvas.target, canvas.size, memory, scene::draw)
        rethrow()
        if (isBehind()) wake()
    }

    override fun close() = inFrame {
        try {
            scene.close()
        } finally {
            recomposer.close()
            // Both have only cancelled what they ran.
            // An effect may have a `finally` to run,
            // and Compose holds a recomposer until its own has.
            dispatcher.runUntil()
            owner.setLifecycleState(Lifecycle.State.DESTROYED)
        }
    }

    private fun advance(nanos: Long) {
        dispatcher.runUntil(nanos)
        recomposer.performFrame(nanos)
        rethrow()
    }

    // Twice if the content came to another size:
    // popups are placed in that.
    private fun layOut() {
        scene.size = bounds
        scene.measureAndLayout()
        if (scene.size != bounds) {
            scene.size = bounds
            scene.measureAndLayout()
        }
    }

    private fun MeasureScope.measure(content: List<Measurable>, given: Constraints): MeasureResult {
        val limits =
            Constraints(
                maxWidth = room.width,
                maxHeight = if (fit) Constraints.Infinity else room.height,
            )
        val placed = content.map { it.measure(limits) }
        val width = placed.maxOfOrNull { it.width } ?: 0
        val height = placed.maxOfOrNull { it.height } ?: 0
        wanted = IntSize(width, height)
        // Compose centres what comes to more than it was given.
        return layout(given.constrainWidth(width), given.constrainHeight(height)) {
            placed.forEach { it.place(0, 0) }
        }
    }

    // Whether something changed too late for this frame to show it.
    private fun isBehind() =
        recomposer.hasPendingWork() || scene.hasPendingMeasureOrLayout || scene.size != bounds

    // Whether it was a scroll that something took.
    private fun send(pointer: Pointed, nanos: Long): Boolean {
        val (type, at) =
            when (pointer) {
                is Pointed.Move -> PointerEventType.Move to pointer.content
                is Pointed.Down -> PointerEventType.Press to pointer.content
                is Pointed.Up -> PointerEventType.Release to pointer.content
                is Pointed.Scroll -> PointerEventType.Scroll to pointer.content.at
                is Pointed.Leave -> PointerEventType.Exit to last
                is Pointed.Cancel -> {
                    down = false
                    scene.cancelPointerInput()
                    return false
                }
            }
        last = at
        val changed = pointer is Pointed.Down || pointer is Pointed.Up
        if (changed) down = pointer is Pointed.Down
        val by = (pointer as? Pointed.Scroll)?.content?.by
        val result =
            scene.sendPointerEvent(
                eventType = type,
                position = Offset(at.x, at.y),
                scrollDelta = by?.let { Offset(it.x, it.y) } ?: Offset.Zero,
                timeMillis = nanos / NANOS_PER_MILLI,
                buttons = PointerButtons(isPrimaryPressed = down),
                button = PointerButton.Primary.takeIf { changed },
            )
        return by != null && result !in untaken
    }

    // By its shortcut, as Compose has no other way in.
    private fun copy() {
        for (type in listOf(KeyEventType.KeyDown, KeyEventType.KeyUp)) {
            scene.sendKeyEvent(
                KeyEvent(Key.C, type, isCtrlPressed = !onMac, isMetaPressed = onMac),
            )
        }
    }

    private fun tell(event: Event) {
        events += event
        wakeUnlessDrawing()
    }

    private fun wakeUnlessDrawing() {
        if (Thread.currentThread() !== drawing) wake()
    }

    private inline fun <T> inFrame(draw: () -> T): T {
        drawing = Thread.currentThread()
        try {
            return draw()
        } finally {
            drawing = null
        }
    }

    private fun rethrow() {
        thrown?.let { throw it }
    }

    private inner class Window(private val size: () -> IntSize) : WindowInfo {
        override val isWindowFocused = true
        override val containerSize
            get() = size()
        override val containerDpSize
            get() = with(scene.density) { size().toSize().toDpSize() }
    }
}

// The colon may also follow a host, as in
// `localhost:3000`, or a drive's letter.
private fun String.hasScheme(): Boolean {
    val scheme = substringBefore(':', missingDelimiterValue = "")
    return scheme != "localhost" && scheme.matches(Regex("[A-Za-z][A-Za-z0-9+-]+"))
}

private fun ClipEntry.text(): String? {
    val held = asAwtTransferable?.takeIf { it.isDataFlavorSupported(DataFlavor.stringFlavor) }
    return held?.getTransferData(DataFlavor.stringFlavor) as? String
}

// An arrow for one that isn't Java's.
private fun PointerIcon.named(): Cursor {
    // Compose's class for it is internal, if public to Java.
    val held = runCatching { javaClass.getMethod("getCursor").invoke(this) }.getOrNull()
    return when ((held as? JavaCursor)?.type) {
        JavaCursor.CROSSHAIR_CURSOR -> Cursor.Crosshair
        JavaCursor.TEXT_CURSOR -> Cursor.Caret
        JavaCursor.WAIT_CURSOR -> Cursor.Wait
        JavaCursor.HAND_CURSOR -> Cursor.Hand
        JavaCursor.MOVE_CURSOR -> Cursor.Move
        JavaCursor.N_RESIZE_CURSOR -> Cursor.North
        JavaCursor.NE_RESIZE_CURSOR -> Cursor.NorthEast
        JavaCursor.E_RESIZE_CURSOR -> Cursor.East
        JavaCursor.SE_RESIZE_CURSOR -> Cursor.SouthEast
        JavaCursor.S_RESIZE_CURSOR -> Cursor.South
        JavaCursor.SW_RESIZE_CURSOR -> Cursor.SouthWest
        JavaCursor.W_RESIZE_CURSOR -> Cursor.West
        JavaCursor.NW_RESIZE_CURSOR -> Cursor.NorthWest
        else -> Cursor.Arrow
    }
}

private fun Moment.nanos() = (seconds * NANOS_PER_SECOND).toLong()

private fun Moment.space() = IntSize(room.width.toInt(), room.height.toInt())
