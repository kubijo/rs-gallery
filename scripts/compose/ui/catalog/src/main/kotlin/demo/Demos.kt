package demo

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.VerticalScrollbar
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollbarAdapter
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.Button
import androidx.compose.material.ButtonDefaults
import androidx.compose.material.CircularProgressIndicator
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Surface
import androidx.compose.material.Switch
import androidx.compose.material.SwitchDefaults
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import gallery.Embed
import kotlinx.coroutines.delay

enum class Density {
    Cozy,
    Roomy,
}

// Material's buttons keep the arrow by themselves.
internal val hand = Modifier.pointerHoverIcon(PointerIcon.Hand)

@Embed("primary-button")
@Composable
fun PrimaryButton(
    label: String,
    accent: Color,
    enabled: Boolean = true,
    density: Density = Density.Cozy,
    onClick: () -> Unit,
) {
    val colors = ButtonDefaults.buttonColors(backgroundColor = accent, contentColor = Color.White)
    Button(onClick, if (enabled) hand else Modifier, enabled = enabled, colors = colors) {
        Text(label, Modifier.padding(if (density == Density.Roomy) 12.dp else 0.dp))
    }
}

@Embed("setting")
@Composable
fun Setting(title: String, on: Boolean, onChange: (Boolean) -> Unit) {
    MaterialTheme {
        Surface {
            Row(
                Modifier.width(280.dp)
                    .toggleable(on, role = Role.Switch, onValueChange = onChange)
                    .padding(16.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(title)
                // By default an off thumb is as white as the card under it.
                val colors = SwitchDefaults.colors(uncheckedThumbColor = Color.LightGray)
                Switch(on, onCheckedChange = null, colors = colors)
            }
        }
    }
}

@Embed("text")
@Composable
fun Words(width: Int = 0) {
    Surface(if (width > 0) Modifier.width(width.dp) else Modifier) {
        SelectionContainer {
            Column(Modifier.padding(12.dp), Arrangement.spacedBy(6.dp)) {
                Text("The default family, long enough that a narrow stage has to wrap it")
                Text("Bold", fontWeight = FontWeight.Bold)
                Text("0O 1lI fixed", fontFamily = FontFamily.Monospace)
            }
        }
    }
}

@Embed("link")
@Composable
fun Link() = Surface {
    val text = buildAnnotatedString {
        withLink(LinkAnnotation.Url("https://github.com/kubijo/rs-gallery")) {
            append("rs-gallery")
        }
    }
    Text(text, color = Color.Blue, textDecoration = TextDecoration.Underline)
}

@Embed("grey")
@Composable
fun Grey() = Box(Modifier.size(64.dp).background(Color(0xFF808080)))

@Embed("blank")
@Composable
fun Blank() = Box(Modifier.size(64.dp))

@Embed("bar")
@Composable
fun Bar(wide: Boolean, onRest: () -> Unit) {
    val width by animateDpAsState(if (wide) 240.dp else 80.dp) { onRest() }
    Box(Modifier.width(240.dp)) { Box(Modifier.size(width, 24.dp).background(Color(0xFF6C9CD8))) }
}

@Embed("spinner")
@Composable
fun Spinner() = CircularProgressIndicator()

@Embed("later")
@Composable
fun Later(millis: Long, onShown: (Long) -> Unit) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(millis) {
        delay(millis)
        shown = true
        onShown(millis)
    }
    Surface { Text(if (shown) "after the delay" else "before the delay", Modifier.padding(12.dp)) }
}

@Embed("list")
@Composable
fun Rows(count: Int, onRow: (Int, Float) -> Unit) {
    Surface {
        Row {
            val state = rememberLazyListState()
            LazyColumn(Modifier.weight(1f), state) {
                items(count) { row ->
                    val across = Modifier.fillMaxWidth().height(48.dp).padding(4.dp).then(hand)
                    Button({ onRow(row, row / 2f) }, across) { Text("Row $row") }
                }
            }
            VerticalScrollbar(rememberScrollbarAdapter(state), Modifier.fillMaxHeight())
        }
    }
}

@Embed("throws-first")
@Composable
fun ThrowsFirst(): Unit = error("thrown while first composed")

@Embed("throws-drawing")
@Composable
fun ThrowsDrawing() {
    var pressed by remember { mutableStateOf(false) }
    Canvas(hand.size(64.dp).clickable { pressed = true }) {
        drawRect(Color.Gray)
        check(!pressed) { "thrown while drawn" }
    }
}

@Embed("throws-later")
@Composable
fun ThrowsLater() {
    var pressed by remember { mutableStateOf(false) }
    check(!pressed) { "thrown while recomposed" }
    Button({ pressed = true }, hand) { Text("Break it") }
}
