@file:OptIn(InternalCoroutinesApi::class)

package gallery.host

import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Delay
import kotlinx.coroutines.DisposableHandle
import kotlinx.coroutines.InternalCoroutinesApi
import kotlinx.coroutines.Runnable
import java.util.concurrent.PriorityBlockingQueue
import java.util.concurrent.atomic.AtomicLong
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.resume

// Runs a stage's coroutines as its frames are drawn,
// on the scene's clock, now at `start`.
//
// `onTask` is called for each task as it is queued,
// on whatever thread queues it.
internal class FrameDispatcher(start: Long, private val onTask: () -> Unit = {}) :
    CoroutineDispatcher(),
    Delay {
    private class Task(val at: Long, val order: Long, val block: Runnable)

    private val tasks = PriorityBlockingQueue<Task>(11, compareBy(Task::at, Task::order))
    private val queued = AtomicLong()

    @Volatile private var now = start

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        queue(now, block)
    }

    override fun scheduleResumeAfterDelay(
        timeMillis: Long,
        continuation: CancellableContinuation<Unit>,
    ) {
        val waiting =
            invokeOnTimeout(timeMillis, { continuation.resume(Unit) }, continuation.context)
        continuation.invokeOnCancellation { waiting.dispose() }
    }

    override fun invokeOnTimeout(
        timeMillis: Long,
        block: Runnable,
        context: CoroutineContext,
    ): DisposableHandle {
        val task = queue(after(timeMillis), block)
        return DisposableHandle { tasks.remove(task) }
    }

    private fun queue(at: Long, block: Runnable): Task {
        val task = Task(at, queued.getAndIncrement(), block)
        tasks += task
        onTask()
        return task
    }

    private fun after(timeMillis: Long): Long =
        if (timeMillis >= (Long.MAX_VALUE - now) / NANOS_PER_MILLI) {
            Long.MAX_VALUE
        } else {
            now + timeMillis * NANOS_PER_MILLI
        }

    // Runs what falls due by `nanos`, in order,
    // along with what that queues in turn.
    fun runUntil(nanos: Long = now) {
        while (true) {
            val due = tasks.peek()?.takeIf { it.at <= nanos } ?: break
            // Another thread may have cancelled it since.
            if (!tasks.remove(due)) continue
            now = maxOf(now, due.at)
            due.block.run()
        }
        now = maxOf(now, nanos)
    }

    // Nanoseconds until the next task falls due;
    // null while none ever will.
    fun untilNext(): Long? =
        tasks.peek()?.takeIf { it.at < Long.MAX_VALUE }?.let { maxOf(it.at - now, 0) }
}
