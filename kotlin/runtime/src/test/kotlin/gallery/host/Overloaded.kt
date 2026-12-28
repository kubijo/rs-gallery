package gallery.host

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import gallery.Embed

@Embed("overloaded")
@Composable
fun Overloaded(text: String, color: Color) = Unit

@Composable
fun Overloaded(size: Int, color: Color) = Unit
