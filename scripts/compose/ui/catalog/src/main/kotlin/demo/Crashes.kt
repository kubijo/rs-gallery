package demo

import androidx.compose.material.Button
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import gallery.Embed
import org.jetbrains.skia.ImageInfo
import org.jetbrains.skia.Surface
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread

@Embed("loops")
@Composable
fun Loops() {
    var pressed by remember { mutableStateOf(false) }
    var turns = 0
    while (pressed) turns++
    Button({ pressed = true }, hand) { Text("Never return") }
}

private val lock = Any()

@Embed("deadlocks")
@Composable
fun Deadlocks(now: Boolean) {
    if (now) {
        val taken = CountDownLatch(1)
        thread(isDaemon = true) {
            synchronized(lock) {
                taken.countDown()
                Thread.sleep(Long.MAX_VALUE)
            }
        }
        taken.await()
        synchronized(lock) {}
    }
    Text("Not waiting")
}

@Embed("crashes")
@Composable
fun Crashes(now: Boolean) {
    if (now) {
        val side = 64
        val nowhere = 0x1000L
        Surface.makeRasterDirect(ImageInfo.makeN32Premul(side, side), nowhere, side * 4)
            .canvas
            .clear(-1)
    }
    Text("Not crashed")
}
