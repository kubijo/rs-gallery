package gallery.host

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material.OutlinedTextField
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import gallery.Embed
import gallery.wire.Arg
import gallery.wire.Focus
import gallery.wire.Held
import gallery.wire.Keyed
import gallery.wire.Layout
import gallery.wire.Node
import gallery.wire.Pointed
import gallery.wire.Press
import gallery.wire.Spot
import gallery.wire.Value
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull

private var text by mutableStateOf("")
private var clicks = 0

private fun Modifier.named(name: String) = semantics { contentDescription = name }

// Its text is the scene's to keep, by a kind of field
// that Compose has a newer one for, but components still use.
@Embed("field-of-a-scene")
@Composable
@Suppress("DEPRECATION")
fun FieldOfAScene(value: String, onChange: (String) -> Unit) =
    BasicTextField(value, onChange, Modifier.named("name").size(80.dp, 20.dp))

@Embed("field")
@Composable
fun Field() = FieldOfAScene(text) { text = it }

private var state = TextFieldState()

@Embed("field-with-a-state")
@Composable
fun FieldWithAState() = BasicTextField(state, Modifier.named("name").size(80.dp, 20.dp))

@Embed("field-of-one-line")
@Composable
fun FieldOfOneLine() = BasicTextField(
    state,
    Modifier.named("name").size(80.dp, 20.dp),
    lineLimits = TextFieldLineLimits.SingleLine,
)

@Embed("field-of-material")
@Composable
fun FieldOfMaterial() =
    OutlinedTextField(state, label = { Text("Name") }, placeholder = { Text("in full") })

@Embed("form")
@Composable
fun Form() = Column {
    Field()
    Box(Modifier.named("save").size(20.dp).clickable { clicks += 1 })
    Box(Modifier.size(20.dp))
}

@Embed("focused-at-once")
@Composable
fun FocusedAtOnce() {
    val here = remember { FocusRequester() }
    Box(Modifier.named("here").focusRequester(here).size(20.dp).clickable {})
    LaunchedEffect(Unit) { here.requestFocus() }
}

@Composable
private fun Opening(button: Modifier = Modifier, open: @Composable (close: () -> Unit) -> Unit) =
    Box(Modifier.size(80.dp)) {
        var isOpen by remember { mutableStateOf(false) }
        Box(button.named("open").size(20.dp).clickable { isOpen = true })
        if (isOpen) open { isOpen = false }
    }

@Embed("refuses")
@Composable
fun Refuses() =
    Box(Modifier.named("clear").focusProperties { canFocus = false }.size(20.dp).clickable {})

@Embed("opened-by-the-scene")
@Composable
fun OpenedByTheScene(isOpen: Boolean) = Box(Modifier.size(80.dp)) {
    if (isOpen) {
        Popup(properties = PopupProperties(focusable = true)) {
            Box(Modifier.size(40.dp).clickable {})
        }
    }
}

@Embed("opens-a-menu")
@Composable
fun OpensAMenu() = Menu()

@Composable
private fun Menu(button: Modifier = Modifier) = Opening(button) { close ->
    Popup(onDismissRequest = close, properties = PopupProperties(focusable = true)) {
        Box(Modifier.named("item").size(40.dp).clickable(onClick = close))
    }
}

@Embed("focused-at-once-and-opens-a-menu")
@Composable
fun FocusedAtOnceAndOpensAMenu() {
    val here = remember { FocusRequester() }
    Menu(Modifier.focusRequester(here))
    LaunchedEffect(Unit) { here.requestFocus() }
}

@Embed("opens-a-dialog")
@Composable
fun OpensADialog() = Opening { close ->
    Dialog(onDismissRequest = close) {
        Box(Modifier.named("item").size(40.dp).clickable(onClick = close))
    }
}

class KeysTest {
    private val embeds = embedsBeside(this)

    init {
        text = ""
        state = TextFieldState()
        clicks = 0
    }

    // A stage as gallery keeps one: what it last
    // told of, and a frame for each thing that happens.
    private inner class Shown(embed: String, vararg args: Arg) : AutoCloseable {
        private val stage = Stage(embeds.getValue(embed), moment(args = args.toList())) {}
        private var frames = 0
        var args = args.toList()
        lateinit var last: Layout
            private set
        private var nodes = emptyList<Node>()

        init {
            frame()
        }

        fun frame(
            keys: List<Keyed> = emptyList(),
            pointers: List<Pointed> = emptyList(),
            focus: Focus? = null,
        ): Layout {
            frames += 1
            val moment = moment(frames / 60.0, args, pointers, keys).copy(focus = focus)
            last = stage.compose(moment)
            nodes = last.nodes ?: nodes
            return last
        }

        fun focus(name: String) = frame(focus = Focus.On(node(name)))

        fun node(name: String) = all().single { it.label == name }.id

        // What has the keys, by name.
        fun focused(): String? = when (val focus = last.focus) {
            is Focus.Elsewhere -> null
            is Focus.On -> all().single { it.id == focus.content }.label
            is Focus.Whole -> "whole"
        }

        fun type(text: String) = frame(listOf(Keyed.Typed(text))).taken.single()

        // Whether the press was taken.
        fun press(key: String, vararg held: Held): Boolean {
            val press = Press(key, held.toList())
            return frame(listOf(Keyed.Down(press))).taken.single().also {
                frame(listOf(Keyed.Up(press)))
            }
        }

        fun click(x: Float, y: Float) {
            val spot = Spot(x, y)
            for (pointer in listOf(Pointed.Move(spot), Pointed.Down(spot), Pointed.Up(spot))) {
                frame(pointers = listOf(pointer))
            }
        }

        private fun all(): List<Node> {
            fun Node.withAllInIt(): List<Node> =
                listOf(this) + children.flatMap { it.withAllInIt() }
            return nodes.flatMap { it.withAllInIt() }
        }

        override fun close() = stage.close()
    }

    @Test
    fun `what is typed goes into the field that has the keys`() {
        for ((embed, read) in listOf(
            "field" to { text },
            "field-with-a-state" to { "${state.text}" },
        )) {
            Shown(embed).use { shown ->
                assertEquals(false, shown.type("lost"), "$embed, before it has them")
                shown.focus("name")
                assertEquals("name", shown.focused(), embed)
                assertEquals(true, shown.type("Příliš "), embed)
                shown.type("\uD83E\uDD80!")
                assertEquals("Příliš \uD83E\uDD80!", read(), embed)
                assertEquals(true, shown.press("Backspace"), embed)
                shown.press("Backspace")
                assertEquals("Příliš ", read(), "$embed, without half a character")
                shown.type("two\nlines")
                assertEquals("Příliš two\nlines", read(), embed)
                shown.press("A", if (onMac) Held.Meta else Held.Ctrl)
                shown.type("anew")
                assertEquals("anew", read(), embed)
            }
        }
    }

    @Test
    fun `a field whose text the scene keeps is typed into as any other`() {
        fun text(value: String) = Arg("value", Value.Text(value))
        Shown("field-of-a-scene", text("")).use { shown ->
            fun typed(text: String): String {
                shown.type(text)
                val event = shown.last.events.last { it.name == "onChange" }
                val value = (event.values.single() as Value.Text).content
                shown.args = listOf(text(value))
                shown.frame()
                return value
            }
            shown.focus("name")
            assertEquals(listOf("a", "ab", "abcd"), listOf("a", "b", "cd").map(::typed))
        }
    }

    @Test
    fun `a field of Material's goes by its label, and its placeholder while that shows`() {
        Shown("field-of-material").use { shown ->
            shown.focus("Name")
            repeat(60) { shown.frame() }
            assertEquals("Name in full", shown.focused())
            shown.type("Ada")
            shown.frame()
            assertEquals("Name", shown.focused())
        }
    }

    @Test
    fun `a selection is cut and pasted, in one frame each`() {
        text = "Ada Lovelace"
        Shown("field").use { shown ->
            val paste = listOf(Keyed.Paste(", Ada\n"))
            assertEquals(listOf(false), shown.frame(paste).taken, "into nothing")
            shown.focus("name")
            repeat(3) { shown.press("Right", Held.Shift) }
            assertEquals("Ada", shown.frame(listOf(Keyed.Cut)).copied)
            assertEquals(" Lovelace", text)
            shown.press("End")
            assertEquals(listOf(true), shown.frame(paste).taken)
            assertEquals(" Lovelace, Ada\n", text)
        }
    }

    @Test
    fun `tab goes through the components and is untaken past either end`() {
        Shown("form").use { shown ->
            shown.focus("save")
            assertEquals(false, shown.press("Tab"))
            assertEquals("save", shown.focused(), "gallery takes it from there")
            assertEquals(true, shown.press("Tab", Held.Shift))
            assertEquals("name", shown.focused())
            assertEquals(false, shown.press("Tab", Held.Shift))
            assertEquals("name", shown.focused(), "and from there")
        }
    }

    @Test
    fun `a field of several lines types a tab, and is left by one with ctrl`() {
        Shown("form").use { shown ->
            shown.focus("name")
            assertEquals(true, shown.press("Tab"))
            assertEquals("\t", text)
            assertEquals("name", shown.focused())
            assertEquals(true, shown.press("Tab", Held.Ctrl))
            assertEquals("\t", text)
            assertEquals("save", shown.focused())
        }
    }

    @Test
    fun `a key clicks what has the focus`() {
        Shown("form").use { shown ->
            shown.focus("save")
            assertEquals(false, shown.type("x"), "it has no use for text")
            for (key in listOf("Enter", "Space")) shown.press(key)
            assertEquals(2, clicks)
        }
    }

    @Test
    fun `the focus goes where the composable or a press takes it, and away when told`() {
        Shown("focused-at-once").use { shown ->
            assertEquals("here", shown.focused())
            shown.frame(focus = Focus.Elsewhere)
            assertEquals(null, shown.focused())
        }
        Shown("form").use { shown ->
            shown.click(5f, 5f)
            assertEquals("name", shown.focused())
            shown.click(5f, 25f)
            assertEquals("save", shown.focused())
            shown.click(5f, 45f)
            assertEquals("save", shown.focused(), "nothing there takes it")
        }
    }

    @Test
    fun `a component that refuses the focus has none, though it is a node that could`() {
        Shown("refuses").use { shown ->
            shown.focus("clear")
            assertEquals(null, shown.focused())
        }
    }

    @Test
    fun `a menu the scene opens has the keys if the stage was used last`() {
        fun open(isOpen: Boolean) = Arg("isOpen", Value.Flag(isOpen))
        for ((elsewhere, expected) in listOf(null to "whole", Focus.Elsewhere to null)) {
            Shown("opened-by-the-scene", open(false)).use { shown ->
                shown.click(5f, 5f)
                shown.frame(focus = elsewhere)
                shown.args = listOf(open(true))
                repeat(3) { shown.frame() }
                assertEquals(expected, shown.focused(), "told of $elsewhere")
            }
        }
    }

    @Test
    fun `a menu opened by a key has the keys, though the composable took them itself`() {
        Shown("focused-at-once-and-opens-a-menu").use { shown ->
            assertEquals("open", shown.focused())
            shown.frame(focus = shown.last.focus)
            shown.press("Enter")
            shown.frame()
            assertEquals("whole", shown.focused())
            assertEquals(true, shown.press("Escape"))
        }
    }

    @Test
    fun `what follows a key that leaves the stage is typed into nothing`() {
        Shown("field-of-one-line").use { shown ->
            shown.focus("name")
            for ((key, expected) in listOf("Tab" to "", "Escape" to "", "F5" to "x")) {
                val press = Keyed.Down(Press(key, emptyList()))
                shown.frame(listOf(press, Keyed.Typed("x")))
                assertEquals(expected, "${state.text}", "after $key")
            }
        }
    }

    @Test
    fun `escape closes what opened over the content, and is untaken else`() {
        for (embed in listOf("opens-a-menu", "opens-a-dialog")) {
            Shown(embed).use { shown ->
                shown.click(5f, 5f)
                assertEquals("whole", shown.focused(), "$embed has the keys, but nothing in it")
                shown.press("Tab")
                assertEquals("item", shown.focused(), embed)
                assertEquals(true, shown.press("Escape"), embed)
                repeat(2) { shown.frame() }
                assertEquals("open", shown.focused(), "$embed gives them back")
                assertEquals(false, shown.press("Escape"), "$embed is closed")
            }
        }
    }

    @Test
    fun `every key of egui's that Java has is one of Compose's`() {
        val others =
            """
            OpenCurlyBracket CloseCurlyBracket Pipe Questionmark Exclamationmark IntlBackslash
            F25 F26 F27 F28 F29 F30 F31 F32 F33 F34 F35
            BrowserBack BrowserForward BrowserRefresh BrowserSearch BrowserHome BrowserFavorites
            BrowserStop MediaPlayPause MediaTrackNext MediaTrackPrevious MediaStop
            AudioVolumeMute AudioVolumeDown AudioVolumeUp LaunchMail LaunchApp1 LaunchApp2
            ShiftLeft ShiftRight ControlLeft ControlRight AltLeft AltRight SuperLeft SuperRight
            PrintScreen Fn Eject Power Sleep
            """
        val messages = assertNotNull(javaClass.getResource("/messages.json")).readText()
        val keys = Json.parseToJsonElement(messages).jsonObject.getValue("keys").jsonArray
        val unknown = keys.map { it.jsonPrimitive.content }.filter { keyNamed(it) == null }
        assertEquals(others.trim().split(Regex("\\s+")).toSet(), unknown.toSet())
    }
}
