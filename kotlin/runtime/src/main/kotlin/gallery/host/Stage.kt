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
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusManager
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
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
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
import androidx.navigationevent.NavigationEventInput
import gallery.wire.Canvas
import gallery.wire.Cursor
import gallery.wire.Event
import gallery.wire.Focus
import gallery.wire.Keyed
import gallery.wire.Layout
import gallery.wire.Moment
import gallery.wire.Pointed
import gallery.wire.Press
import gallery.wire.Size
import gallery.wire.Spot
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.awaitCancellation
import java.awt.datatransfer.DataFlavor
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicReference
import androidx.compose.ui.layout.Layout as ComposeLayout
import java.awt.Cursor as JavaCursor
import java.awt.datatransfer.Clipboard as JavaClipboard

private const val NANOS_PER_SECOND = 1e9
internal const val NANOS_PER_MILLI = 1_000_000L
private const val WINDOW_HEIGHT = 2_048

// What a scroll comes back as when nothing
// under the pointer took it.
private val untaken =
    setOf(PointerEventResult(), PointerEventResult(dispatchedToAPointerInputModifier = true))

// The keys that take the focus off a stage.
private val leaving = setOf("Tab", "Escape")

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

    // And so is the clipboard. It is the user's:
    // a stage can put text there, and reads nothing.
    // Compose's own would read it, unless the JVM is headless.
    private val copied = AtomicReference<String>()
    private val clipboard =
        object : Clipboard {
            // Asking for it throws where there is none.
            @Suppress("OVERRIDE_DEPRECATION")
            override val nativeClipboard = JavaClipboard("a stage's")

            override suspend fun getClipEntry(): ClipEntry? = null

            override suspend fun setClipEntry(clipEntry: ClipEntry?) {
                copied.set(clipEntry?.text() ?: return)
                wakeUnlessDrawing()
            }
        }

    // Off the last component, Tab goes on to gallery's own:
    // a move Compose is told was made for it leaves
    // the focus alone, and the key untaken.
    private val beyond =
        object : FocusManager {
            override fun clearFocus(force: Boolean) = Unit

            override fun moveFocus(focusDirection: FocusDirection) = true
        }
    private val nodes = Nodes()
    private val back = Back()

    // The field that has the keys, as an input method writes into it.
    private var field: PlatformTextInputMethodRequest? = null
    private var cursor = Cursor.Arrow
    private val platform =
        object : PlatformContext.Empty() {
            override val architectureComponentsOwner = owner
            override val windowInfo = within
            override val uriHandler = opener
            override val clipboard = this@Stage.clipboard
            override val parentFocusManager = beyond
            override val semanticsOwnerListener = nodes

            override suspend fun startInputMethod(
                request: PlatformTextInputMethodRequest,
            ): Nothing {
                field = request
                try {
                    awaitCancellation()
                } finally {
                    if (field === request) field = null
                }
            }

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

    // Whether it was pressed or given the keys
    // since a press elsewhere, or since it lost them.
    private var used = false

    init {
        try {
            inFrame {
                owner.navigationEventDispatcher.addInput(back)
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
        moment.focus?.let(::give)
        var scrolled = false
        for (pointer in moment.pointers) scrolled = send(pointer, nanos) || scrolled
        val taken = typeAll(moment.keys)
        val hasInput = moment.focus != null || moment.pointers.isNotEmpty() || taken.isNotEmpty()
        // What a callback told the scene comes back as arguments
        // with the next frame. Composed again without them,
        // a field typed into returns to the text it had,
        // and its caret to the start.
        if (hasInput && events.isEmpty()) {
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
            taken = taken,
            focus = focus(),
            nodes = nodes.news(redrawn = scene.hasPendingDraw),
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
        used = used || down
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

    private fun give(focus: Focus) {
        if (focus is Focus.Elsewhere) scene.focusManager.releaseFocus()
        used = when (focus) {
            is Focus.Elsewhere -> false
            is Focus.On -> nodes.focus(focus.content)
            is Focus.Whole -> true
        }
    }

    private fun focus(): Focus {
        // A menu that opens has the keys before anything in it does.
        val isOpen = used && back.isHeard
        val focused = nodes.focused()
        return when {
            !scene.focusManager.hasFocus -> if (isOpen) Focus.Whole else Focus.Elsewhere
            focused != null -> Focus.On(focused)
            else -> Focus.Whole
        }
    }

    // Whether something took each. A Tab or an Escape that nothing did
    // leaves the stage, so what follows it isn't for what is on it.
    private fun typeAll(keys: List<Keyed>): List<Boolean> {
        var isLeft = false
        return keys.map { keyed ->
            val isTaken = !isLeft && type(keyed)
            isLeft = isLeft || (!isTaken && keyed is Keyed.Down && keyed.content.key in leaving)
            isTaken
        }
    }

    // Whether something took it.
    private fun type(keyed: Keyed): Boolean = when (keyed) {
        is Keyed.Down -> press(keyed.content, KeyEventType.KeyDown)
        is Keyed.Up -> press(keyed.content, KeyEventType.KeyUp)
        // Compose drops a line break or a tab that is typed.
        is Keyed.Typed ->
            if (keyed.content.any(Char::isISOControl)) {
                write(keyed.content)
            } else {
                all(keyed.content.codePoints().toArray().map(::typed))
            }
        is Keyed.Copy -> all(shortcut(Key.C))
        is Keyed.Cut -> all(shortcut(Key.X))
        // Its own shortcut has a field read the clipboard
        // on another thread, for however long that takes.
        is Keyed.Paste -> write(keyed.content)
    }

    private fun press(press: Press, type: KeyEventType): Boolean {
        val key = keyNamed(press.key) ?: return false
        val isStepBack = key == Key.Escape && type == KeyEventType.KeyDown
        return scene.sendKeyEvent(pressed(key, type, press.held)) || (isStepBack && back.go())
    }

    // Whether something took any of `events`.
    private fun all(events: List<KeyEvent>): Boolean = events.count { scene.sendKeyEvent(it) } > 0

    // Over what is selected, with the caret behind it.
    private fun write(text: String): Boolean {
        val field = field ?: return false
        field.editText { commitText(text, 1) }
        return true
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

    // What Escape does where no component takes it:
    // a step back, by which a menu or a dialog closes.
    private class Back : NavigationEventInput() {
        var isHeard = false
            private set

        override fun onHasEnabledHandlersChanged(hasEnabledHandlers: Boolean) {
            isHeard = hasEnabledHandlers
        }

        fun go(): Boolean = isHeard.also { if (it) dispatchOnBackCompleted() }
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
