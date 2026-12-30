package demo

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import gallery.Embed

// Outside gallery's packages, as a catalog's composables are.

class Build {
    override fun toString() = "the first"
}

@Embed("of-a-module")
@Composable
fun OfAModule() {
    val side by remember { mutableIntStateOf(50) }
    Box(Modifier.size(side.dp))
}
