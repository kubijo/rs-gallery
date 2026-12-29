@file:OptIn(ExperimentalComposeUiApi::class, InternalComposeUiApi::class)

package gallery.host

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import gallery.wire.Held
import java.awt.Component
import java.awt.event.KeyEvent as JavaKeyEvent

internal val onMac = System.getProperty("os.name").startsWith("Mac")
private val betweenWords = Regex("(?<=[a-z])(?=[A-Z])")

// An event of Java's has to come from somewhere.
private val nowhere = object : Component() {}

// The key that egui calls `name`, if Java knows it.
internal fun keyNamed(name: String): Key? {
    val constant =
        when (name) {
            "Backslash" -> "BACK_SLASH"
            "Backspace" -> "BACK_SPACE"
            "Backtick" -> "BACK_QUOTE"
            "Menu" -> "CONTEXT_MENU"
            else -> name.replace(betweenWords, "_").uppercase()
        }
    return try {
        Key(JavaKeyEvent::class.java.getField("VK_$constant").getInt(null))
    } catch (_: NoSuchFieldException) {
        null
    }
}

internal fun pressed(key: Key, type: KeyEventType, held: Collection<Held>) = KeyEvent(
    key,
    type,
    isCtrlPressed = Held.Ctrl in held,
    isMetaPressed = Held.Meta in held,
    isAltPressed = Held.Alt in held,
    isShiftPressed = Held.Shift in held,
)

// What presses and lets go of the shortcut `key` is part of.
internal fun shortcut(key: Key): List<KeyEvent> {
    val held = setOf(if (onMac) Held.Meta else Held.Ctrl)
    return listOf(KeyEventType.KeyDown, KeyEventType.KeyUp).map { pressed(key, it, held) }
}

// Compose reads a character only off an event of Java's.
internal fun typed(codePoint: Int): KeyEvent {
    val char = Character.toChars(codePoint).first()
    val event =
        JavaKeyEvent(
            nowhere,
            JavaKeyEvent.KEY_TYPED,
            0,
            0,
            JavaKeyEvent.VK_UNDEFINED,
            char,
        )
    return KeyEvent(Key.Unknown, KeyEventType.Unknown, codePoint, nativeEvent = event)
}
