package gallery.wire

import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlin.test.Test
import kotlin.test.assertEquals

// Reads each message of `messages.json`,
// which gallery's Rust tests write, and writes it back.
class WireTest {
    private val messages =
        Json.parseToJsonElement(checkNotNull(javaClass.getResource("/messages.json")).readText())
            .jsonObject

    @Test
    fun `every request means the same on both sides`() = returned("requests", Request.serializer())

    @Test
    fun `every reply means the same on both sides`() = returned("replies", Reply.serializer())

    private fun <T> returned(kind: String, serializer: KSerializer<T>) {
        for (written in messages.getValue(kind).jsonArray) {
            val read = Json.decodeFromJsonElement(serializer, written)
            assertEquals(
                written.withoutNulls(),
                Json.encodeToJsonElement(serializer, read).withoutNulls(),
            )
        }
    }
}

// Rust writes a `None` as a null,
// which Kotlin leaves out and Rust reads all the same.
private fun JsonElement.withoutNulls(): JsonElement = when (this) {
    is JsonObject ->
        JsonObject(filterValues { it !is JsonNull }.mapValues { it.value.withoutNulls() })
    is JsonArray -> JsonArray(map { it.withoutNulls() })
    else -> this
}
