@file:OptIn(InternalComposeUiApi::class)

package gallery.host

import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.platform.registerSkikoComposeImplementation
import gallery.wire.Reply
import gallery.wire.Request
import kotlinx.serialization.json.Json
import java.net.URL
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class HostTest {
    @Test
    fun `an exception with no stack trace is still told by its message`() {
        val bare = object : IllegalArgumentException("no luck") {
            override fun fillInStackTrace() = this
        }
        assertEquals("no luck", assertIs<Reply.Failed>(failed(bare)).content.message)
    }

    @Test
    fun `a stuck call is told by the stack of its own thread`() {
        val waits = CountDownLatch(1)
        val stuck = thread(isDaemon = true) { waits.await() }
        while (stuck.state != Thread.State.WAITING) Thread.onSpinWait()
        val told = told(Stuck("it didn't return", stuck)).decodeToString()
        waits.countDown()
        val reply = Json.decodeFromString(Reply.serializer(), told)
        val failure = assertIs<Reply.Failed>(reply).content
        assertEquals("it didn't return", failure.message)
        assertContains(failure.stack.orEmpty(), "CountDownLatch.await")
    }

    @Test
    fun `the interrupt of a stopped call is not left to the next`() {
        Thread.currentThread().interrupt()
        assertTrue(settle())
        assertFalse(Thread.currentThread().isInterrupted)
    }

    @Test
    fun `a warm-up draws text on a surface`() {
        registerSkikoComposeImplementation()
        val drawn = warmUp()
        val white: Byte = -1
        assertEquals(List(4) { white }, drawn.takeLast(4), "the corner's pixel is white")
        assertTrue(drawn.any { it != white }, "and the text is not")
    }

    @Test
    fun `a thread that is not Java's can load resources too`() {
        val request = Json.encodeToString(Request.serializer(), Request.Forget(0u))
        var found: URL? = null
        val foreign = thread {
            val current = Thread.currentThread()
            current.contextClassLoader = null
            handle(request.encodeToByteArray(), 0)
            found = current.contextClassLoader?.getResource("messages.json")
        }
        foreign.join()
        assertNotNull(found)
    }
}
