package demo

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material.Button
import androidx.compose.material.DropdownMenu
import androidx.compose.material.DropdownMenuItem
import androidx.compose.material.MaterialTheme
import androidx.compose.material.OutlinedTextField
import androidx.compose.material.Surface
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import gallery.Embed

// The town is in the older kind of field,
// as the newer one keeps its text itself.
@Embed("address")
@Composable
@Suppress("DEPRECATION")
fun Address(town: String, onTown: (String) -> Unit, onSave: (String) -> Unit) = MaterialTheme {
    Surface {
        Column(Modifier.width(280.dp).padding(16.dp), Arrangement.spacedBy(8.dp)) {
            val name = rememberTextFieldState()
            OutlinedTextField(
                name,
                label = { Text("Name") },
                lineLimits = TextFieldLineLimits.SingleLine,
            )
            OutlinedTextField(town, onTown, label = { Text("Town") }, singleLine = true)
            Button({ onSave(name.text.toString()) }, hand) { Text("Save") }
        }
    }
}

@Embed("menu")
@Composable
fun Menu(onPick: (String) -> Unit) = MaterialTheme {
    Surface {
        Box(Modifier.padding(12.dp)) {
            var isOpen by remember { mutableStateOf(false) }
            Button({ isOpen = true }, hand) { Text("Sort by") }
            DropdownMenu(isOpen, onDismissRequest = { isOpen = false }) {
                for (order in listOf("Name", "Date", "Size")) {
                    val pick = {
                        isOpen = false
                        onPick(order)
                    }
                    DropdownMenuItem(pick, hand) { Text(order) }
                }
            }
        }
    }
}
