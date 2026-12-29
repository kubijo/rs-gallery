package gallery.host

import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.progressSemantics
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.password
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.Popup
import gallery.Embed
import gallery.wire.Area
import gallery.wire.Node
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import gallery.wire.Role as WireRole

private var slid by mutableStateOf(0f)

@Embed("controls")
@Composable
fun Controls() = Column {
    Row(Modifier.clickable(role = Role.Button) {}) {
        Box(Modifier.semantics { contentDescription = "a disk" }.size(5.dp))
        BasicText("Save")
        BasicText("now")
    }
    Box(Modifier.clickable(enabled = false) {}) { BasicText("Undo") }
    Box(Modifier.toggleable(true, role = Role.Checkbox) {}) { BasicText("Bold") }
    Box(Modifier.triStateToggleable(ToggleableState.Indeterminate) {}) { BasicText("All") }
    Box(Modifier.toggleable(false, role = Role.Switch) {}) { BasicText("Wi-Fi") }
    Box(Modifier.selectable(true, role = Role.RadioButton) {}) { BasicText("Large") }
    Box(Modifier.selectable(true, role = Role.Tab) {}) { BasicText("Home") }
    Box(Modifier.clickable(role = Role.DropdownList) {}) { BasicText("Prague") }
    Box(Modifier.progressSemantics(3f, 1f..5f).semantics { setProgress { true } }.size(5.dp))
    Box(Modifier.progressSemantics(0.5f).size(5.dp))
    Box(Modifier.progressSemantics().size(5.dp))
    val name = rememberTextFieldState("Ada")
    BasicTextField(name, Modifier.semantics { contentDescription = "Name" })
    BasicTextField(name, Modifier.semantics { password() })
    BasicTextField(name, readOnly = true)
}

@Embed("words")
@Composable
fun Words() = Column {
    BasicText("Heading", Modifier.semantics { heading() })
    BasicText("plain")
    BasicText("")
    BasicText("Battery", Modifier.semantics { stateDescription = "low" })
    BasicText(
        buildAnnotatedString {
            append("See ")
            withLink(LinkAnnotation.Url("https://example.com/terms")) { append("the terms") }
            append(" and ")
            withLink(LinkAnnotation.Url("https://example.com/help")) { append("help") }
        },
    )
    BasicText(
        buildAnnotatedString {
            withLink(LinkAnnotation.Url("https://example.com/docs")) { append("Docs") }
        },
    )
    Box(Modifier.semantics { contentDescription = "A chart" }.size(5.dp))
    Box(Modifier.semantics { hideFromAccessibility() }) { BasicText("in one that hides") }
    BasicText("hidden", Modifier.semantics { hideFromAccessibility() })
    Box(Modifier.focusable().size(5.dp))
}

@Embed("scrolling")
@Composable
fun Scrolling() = Column(Modifier.size(20.dp, 30.dp).verticalScroll(rememberScrollState())) {
    for (row in 1..3) Box(Modifier.semantics { contentDescription = "$row" }.size(20.dp))
}

@Embed("sliding")
@Composable
fun Sliding() = Box(Modifier.size(80.dp)) {
    Box(
        Modifier
            .graphicsLayer { translationX = slid }
            .semantics { contentDescription = "it" }
            .size(10.dp),
    )
}

@Embed("opened")
@Composable
fun Opened() = Box(Modifier.offset(5.dp, 5.dp).size(80.dp)) {
    BasicText("below", Modifier.semantics { disabled() })
    Popup(offset = IntOffset(30, 30)) {
        Box(Modifier.semantics { contentDescription = "menu" }.size(10.dp))
    }
    Dialog(onDismissRequest = {}) {
        Box(Modifier.semantics { contentDescription = "dialog" }.size(10.dp))
    }
}

class NodesTest {
    private val embeds = embedsBeside(this)

    init {
        slid = 0f
    }

    private fun stage(embed: String) = Stage(embeds.getValue(embed), moment()) {}

    private fun nodes(embed: String): List<Node> =
        stage(embed).use { checkNotNull(it.compose(moment()).nodes) }

    // A line for each, those in it indented.
    private fun written(nodes: List<Node>, indent: String = ""): String =
        nodes.joinToString("") { node ->
            val range = node.range?.let { "${it.value} of ${it.min}..${it.max}" }
            val said =
                listOfNotNull(
                    node.role.string,
                    node.label?.let { "`$it`" },
                    node.description?.let { "($it)" },
                    node.value?.let { "= $it" },
                    range,
                    node.toggled?.string,
                    node.selected?.let { "selected: $it" },
                    "disabled".takeIf { node.disabled },
                    "fixed".takeIf { node.fixed },
                    "focusable".takeIf { node.focusable },
                )
            "$indent${said.joinToString(" ")}\n" + written(node.children, "$indent  ")
        }

    @Test
    fun `a control is told by its role and state`() {
        val expected =
            """
            Button `Save now` (a disk) focusable
            Button `Undo` disabled
            CheckBox `Bold` On focusable
            CheckBox `All` Mixed focusable
            Switch `Wi-Fi` Off focusable
            RadioButton `Large` On focusable
            Tab `Home` selected: true focusable
            ComboBox `Prague` focusable
            Slider 3.0 of 1.0..5.0
            ProgressIndicator 0.5 of 0.0..1.0
            ProgressIndicator
            TextInput `Name` = Ada focusable
            PasswordInput = Ada focusable
            TextInput = Ada fixed focusable
            """
        assertEquals(expected.trimIndent() + "\n", written(nodes("controls")))
    }

    @Test
    fun `a text is told with its links, and what says nothing is passed over`() {
        val expected =
            """
            Heading `Heading`
            Label `plain`
            Group `Battery` = low
            Label `See the terms and help`
              Link `the terms` focusable
              Link `help` focusable
            Link `Docs` focusable
            Group `A chart`
            Label `in one that hides`
            Group focusable
            """
        assertEquals(expected.trimIndent() + "\n", written(nodes("words")))
    }

    @Test
    fun `a node is told whole, and what of it is in sight`() {
        val rows = nodes("scrolling")
        val bounds = listOf(0, 20, 40).map { Area(0, it, 20, it + 20) }
        assertEquals(bounds, rows.map { it.bounds })
        val inSight = rows.map { it.shown.bottom - it.shown.top }
        assertEquals(listOf(20, 10, 0), inSight)
    }

    @Test
    fun `nodes are told again once they change, if only by drawing them elsewhere`() {
        stage("sliding").use { stage ->
            val first = stage.compose(moment())
            assertEquals(0, first.nodes?.single()?.bounds?.left)
            stage.painted(first)
            assertNull(stage.compose(moment()).nodes)
            slid = 30f
            Snapshot.sendApplyNotifications()
            assertEquals(30, stage.compose(moment()).nodes?.single()?.bounds?.left)
        }
    }

    @Test
    fun `what opens over the content comes after it, where it is drawn`() {
        val (below, menu, dialog) = nodes("opened")
        assertEquals("below", below.label)
        assertEquals("menu" to Area(35, 35, 45, 45), menu.label to menu.bounds)
        assertEquals(WireRole.Dialog, dialog.role)
        assertEquals("dialog", dialog.children.single().label)
    }
}
