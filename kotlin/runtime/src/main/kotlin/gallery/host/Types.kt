package gallery.host

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import gallery.wire.Value
import kotlin.metadata.KmClassifier
import kotlin.metadata.KmType
import kotlin.metadata.isNullable
import kotlin.metadata.isSuspend
import kotlin.metadata.jvm.annotations

private const val COLOR = "androidx/compose/ui/graphics/Color"
private const val COMPOSABLE = "androidx/compose/runtime/Composable"

// Values to a callback, as many as `FromKotlin` in Rust reads.
private const val MOST_TOLD = 2

private val plain =
    setOf(
        "kotlin/Boolean",
        "kotlin/Int",
        "kotlin/Long",
        "kotlin/Float",
        "kotlin/Double",
        "kotlin/String",
        COLOR,
    )

// The type as its author wrote it, near enough.
internal fun KmType.written(): String {
    val name = className()?.substringAfterLast('/') ?: "a type parameter"
    if (!name.startsWith("Function")) return if (isNullable) "$name?" else name
    val given = arguments.map { it.type?.written() ?: "*" }
    val called = "(${given.dropLast(1).joinToString()}) -> ${given.last()}"
    return if (isNullable) "($called)?" else called
}

// Whether a scene has values of this type to give and be told.
internal fun KmType.isShared(loader: ClassLoader): Boolean {
    val name = className() ?: return false
    if (name in plain) return true
    if (name.startsWith("kotlin/")) return false
    return Class.forName(name.replace('.', '$').replace('/', '.'), false, loader).isEnum
}

// Whether it is a callback a scene can be told of.
internal fun KmType.isCallback(loader: ClassLoader): Boolean {
    val name = className() ?: return false
    if (
        !name.startsWith("kotlin/Function") ||
        isSuspend ||
        annotations.any { it.className == COMPOSABLE }
    ) {
        return false
    }
    val types = arguments.map { it.type ?: return false }
    val given = types.dropLast(1)
    return types.last().className() == "kotlin/Unit" &&
        given.size <= MOST_TOLD &&
        given.all { it.isShared(loader) && !it.isNullable }
}

private fun KmType.className(): String? = (classifier as? KmClassifier.Class)?.name

// The value as the JVM passes it to a parameter of `type`;
// null when it is of another.
internal fun Value.passedAs(type: KmType, jvm: Class<*>): Any? = when (type.className()) {
    "kotlin/Boolean" -> (this as? Value.Flag)?.content
    "kotlin/Int" -> (this as? Value.Whole)?.content
    "kotlin/Long" -> (this as? Value.Wide)?.content
    "kotlin/Float" -> (this as? Value.Real)?.let { Float.fromBits(it.content) }
    "kotlin/Double" -> (this as? Value.Precise)?.let { Double.fromBits(it.content) }
    "kotlin/String" -> (this as? Value.Text)?.content
    COLOR ->
        (this as? Value.Colour)?.let {
            val color = Color(it.content.toInt())
            // A `Color` is compiled to its `Long`,
            // and a `Color?` to an object.
            if (jvm.isPrimitive) color.value.toLong() else color
        }
    else -> (this as? Value.Text)?.let { constant(jvm, it.content) }
}

// The constant of `type` called `name`;
// null when `type` is no enum.
private fun constant(type: Class<*>, name: String): Any? {
    val constants = type.enumConstants?.map { it as Enum<*> } ?: return null
    return requireNotNull(constants.find { it.name == name }) {
        "${type.simpleName} has no `$name`; it has ${constants.joinToString { it.name }}"
    }
}

internal fun Value.shown(): String = when (this) {
    is Value.Flag -> "the Boolean $content"
    is Value.Whole -> "the Int $content"
    is Value.Wide -> "the Long $content"
    is Value.Real -> "the Float ${Float.fromBits(content)}"
    is Value.Precise -> "the Double ${Double.fromBits(content)}"
    is Value.Text -> "the String \"$content\""
    is Value.Colour -> "the Color #${content.toString(16).padStart(8, '0')}"
    is Value.Default -> "its default"
}

internal fun told(given: Any?): Value = when (given) {
    is Boolean -> Value.Flag(given)
    is Int -> Value.Whole(given)
    is Long -> Value.Wide(given)
    is Float -> Value.Real(given.toRawBits())
    is Double -> Value.Precise(given.toRawBits())
    is String -> Value.Text(given)
    is Enum<*> -> Value.Text(given.name)
    is Color -> Value.Colour(given.toArgb().toUInt())
    else -> error("a scene can't be told of $given")
}
