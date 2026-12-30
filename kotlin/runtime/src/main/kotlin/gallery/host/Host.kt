@file:JvmName("Host")
@file:OptIn(InternalComposeUiApi::class, ExperimentalSkikoApi::class)

package gallery.host

import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.platform.registerSkikoComposeImplementation
import gallery.wire.Failure
import gallery.wire.Moment
import gallery.wire.Reply
import gallery.wire.Request
import kotlinx.serialization.json.Json
import org.jetbrains.skia.DirectContext
import org.jetbrains.skia.GLAssembledInterface
import org.jetbrains.skia.makeGLWithInterface
import org.jetbrains.skiko.ExperimentalSkikoApi
import java.io.File
import java.io.PrintStream

// The least Skia takes. wgpu can have opened
// its device for less than the driver has.
private const val VK_API_VERSION_1_1 = (1 shl 22) or (1 shl 12)

// Packages whose frames a failure skips over
// to find the catalog's line.
private val libraries =
    listOf(
        "gallery.host.",
        "gallery.wire.",
        "android.",
        "androidx.",
        "java.",
        "javax.",
        "jdk.",
        "kotlin.",
        "kotlinx.",
        "org.jetbrains.",
        "sun.",
    )

// The directories and jars of the build that gallery started on.
internal val startedOn = listed("gallery.own", File.pathSeparator)

// The build of the catalog's module that is drawn:
// the one gallery started on, until the first `Reload`.
private var module: Module? = null
private val stages = HashMap<UInt, Stage>()

private fun module(): Module = module ?: firstModule().also { module = it }

internal fun listed(property: String, separator: String): List<String> =
    System.getProperty(property).orEmpty().split(separator).filter { it.isNotEmpty() }

// Kotlin's stdout: stderr, as a headless run's
// stdout lists the files it wrote.
private object Stdout : PrintStream(System.err, true) {
    override fun println(line: Any?) {
        // Compose's `GlobalSnapshotManager` warns that stages
        // first drawn on different threads may race.
        //
        // Those of a catalog's tests are,
        // but are only ever drawn one at a time.
        if (!line.toString().startsWith("GlobalSnapshotManager: ")) super.println(line)
    }
}

// Ask gallery for another frame of its window, from any thread.
internal external fun wake()

// What a stage calls for that: tests have no gallery to ask.
internal var waking: () -> Unit = ::wake

internal fun start(sans: ByteArray, mono: ByteArray): ByteArray = answering {
    System.setOut(Stdout)
    // Without it Compose has nothing to draw with,
    // and says so at the first scene.
    registerSkikoComposeImplementation()
    Fonts.load(sans, mono)
    Reply.Done
}

// Take up this thread's current GL context,
// whose functions `resolve` finds in `loader`.
internal fun lendGl(number: Int, loader: Long, resolve: Long): ByteArray = answering {
    val gl = GLAssembledInterface.createFromNativePointers(loader, resolve)
    Skia.lend(number, DirectContext.makeGLWithInterface(gl))
    Reply.Done
}

// Take up the Vulkan device that wgpu draws on, and its queue.
internal fun lendVulkan(
    number: Int,
    instance: Long,
    physicalDevice: Long,
    device: Long,
    queue: Long,
    queueFamily: Int,
    ofInstance: Long,
    ofDevice: Long,
): ByteArray = answering {
    val context =
        DirectContext.makeVulkan(
            instance,
            physicalDevice,
            device,
            queue,
            queueFamily,
            ofInstance,
            ofDevice,
            VK_API_VERSION_1_1,
        )
    Skia.lend(number, context)
    Reply.Done
}

internal fun handle(request: ByteArray, memory: Long): ByteArray = answering {
    val asked = Json.decodeFromString(Request.serializer(), request.decodeToString())
    // Ahead of `module()`: the first may be one that can't be loaded.
    if (asked is Request.Reload) module = Module(asked.content)
    // Compose loads images and fonts with it.
    Thread.currentThread().contextClassLoader = module().loader
    when (asked) {
        is Request.Compose -> Reply.Composed(stage(asked.content).compose(asked.content))
        is Request.Paint -> {
            checkNotNull(stages[asked.content.stage]) { "no such stage was composed" }
                .paint(asked.content, memory)
            Reply.Done
        }
        is Request.Forget -> {
            stages.remove(asked.content)?.close()
            Reply.Done
        }
        is Request.WarmUp -> {
            warmUp()
            Reply.Done
        }
        is Request.Reload -> Reply.Done
    }
}

// Thrown into a call that doesn't return,
// with the stack it is stuck in.
//
// Coroutines copy an exception they can make
// from a message, and would lose that stack.
internal class Stuck(message: String, thread: Thread) : Error(message) {
    init {
        stackTrace = thread.stackTrace
    }
}

internal fun told(stuck: Throwable): ByteArray = encoded(failed(stuck))

// Has one that came too late thrown here,
// and takes back the interrupt it came with.
internal fun settle(): Boolean = Thread.interrupted()

private fun stage(moment: Moment): Stage = stages.getOrPut(moment.stage) {
    val embeds = module().embeds
    val embed =
        requireNotNull(embeds[moment.embed]) {
            val known =
                if (embeds.isEmpty()) {
                    "there are none"
                } else {
                    "there are ${embeds.keys.joinToString { "`$it`" }}"
                }
            "nothing is marked `@Embed(\"${moment.embed}\")`; $known"
        }
    Stage(embed, moment, waking)
}

private fun answering(answer: () -> Reply): ByteArray = try {
    encoded(answer())
} catch (thrown: Throwable) {
    encoded(failed(thrown))
}

private fun encoded(reply: Reply): ByteArray =
    Json.encodeToString(Reply.serializer(), reply).encodeToByteArray()

internal fun failed(thrown: Throwable): Reply {
    val at =
        thrown.stackTrace.firstOrNull { frame -> libraries.none { frame.className.startsWith(it) } }
    // What `require` throws here answers the scene,
    // and its message says it all.
    val refused =
        thrown is IllegalArgumentException &&
            thrown.stackTrace.firstOrNull()?.className.orEmpty().startsWith("gallery.host.")
    return Reply.Failed(
        Failure(
            message = thrown.message ?: thrown.toString(),
            file = at?.fileName,
            line = at?.lineNumber?.takeIf { it > 0 }?.toUInt(),
            stack = thrown.stackTraceToString().takeUnless { refused },
        ),
    )
}
