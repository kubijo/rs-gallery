package gallery.host

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.yield
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

private const val MILLI = NANOS_PER_MILLI

class FrameDispatcherTest {
    private val start = 5_000 * MILLI
    private val dispatcher = FrameDispatcher(start)
    private val scope = CoroutineScope(dispatcher)
    private val log = mutableListOf<String>()

    @Test
    fun `a delay ends with the frame its time comes in`() {
        scope.launch {
            delay(20)
            log += "done"
        }
        dispatcher.runUntil(start + 19 * MILLI)
        assertEquals(emptyList(), log)
        assertEquals(MILLI, dispatcher.untilNext())
        dispatcher.runUntil(start + 20 * MILLI)
        assertEquals(listOf("done"), log)
        assertNull(dispatcher.untilNext())
    }

    @Test
    fun `delays that end within one frame end in order, each at its own time`() {
        scope.launch {
            delay(30)
            log += "late"
        }
        scope.launch {
            repeat(2) {
                delay(10)
                log += "early"
            }
        }
        dispatcher.runUntil(start + 100 * MILLI)
        assertEquals(listOf("early", "early", "late"), log)
    }

    @Test
    fun `a timeout of what runs on it directly is on the same clock`() {
        scope.launch { log += "${withTimeoutOrNull(10) { delay(50) }}" }
        dispatcher.runUntil(start + 10 * MILLI)
        assertEquals(listOf("null"), log)
        assertNull(dispatcher.untilNext(), "the delay it cut short is not waited for")
    }

    @Test
    fun `an endless delay is never due`() {
        scope.launch { delay(Long.MAX_VALUE) }
        scope.launch {
            yield()
            log += "ran"
        }
        dispatcher.runUntil(start + 1_000 * MILLI)
        assertEquals(listOf("ran"), log)
        assertNull(dispatcher.untilNext())
    }
}
