package gallery.host

import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.Dp
import gallery.Embed

@Embed("needy")
@Composable
fun Needy(
    title: String,
    gap: Dp,
    content: @Composable () -> Unit,
    allows: (Int) -> Boolean,
    onPick: (String?) -> Unit,
    onDrag: (Int, Int, Int) -> Unit,
) {
    if (allows(title.length) && gap.value > 0) content() else onPick(null)
    onDrag(1, 2, 3)
}

object Nested {
    @Embed("nested")
    @Composable
    fun Inner() = Unit
}
