@file:OptIn(ExperimentalSkikoApi::class)

package gallery.host

import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.asComposeCanvas
import gallery.wire.Size
import gallery.wire.Target
import org.jetbrains.skia.BackendRenderTarget
import org.jetbrains.skia.Color
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorSpace
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.DirectContext
import org.jetbrains.skia.FramebufferFormat
import org.jetbrains.skia.ImageInfo
import org.jetbrains.skia.Surface
import org.jetbrains.skia.SurfaceColorFormat
import org.jetbrains.skia.SurfaceOrigin
import org.jetbrains.skiko.ExperimentalSkikoApi

private const val STENCIL_BITS = 8

// Of the texture that `WgpuDeps::render_skia` hands over.
private const val VK_FORMAT_R8G8B8A8_UNORM = 37
private const val VK_IMAGE_TILING_OPTIMAL = 0
private const val VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL = 2
private const val VK_IMAGE_USAGE_TRANSFER_SRC = 0x01
private const val VK_IMAGE_USAGE_TRANSFER_DST = 0x02
private const val VK_IMAGE_USAGE_SAMPLED = 0x04
private const val VK_IMAGE_USAGE_COLOR_ATTACHMENT = 0x10
private const val USAGES =
    VK_IMAGE_USAGE_TRANSFER_SRC or
        VK_IMAGE_USAGE_TRANSFER_DST or
        VK_IMAGE_USAGE_SAMPLED or
        VK_IMAGE_USAGE_COLOR_ATTACHMENT

internal object Skia {
    private val contexts = HashMap<UInt, DirectContext>()

    // Have `context` to draw with, by the number gallery knows it by.
    fun lend(number: Int, context: DirectContext) {
        contexts[number.toUInt()] = context
    }

    // Clear `target` and draw into it.
    // `memory` is the address of a `Target.Memory`.
    fun paint(target: Target, size: Size, memory: Long, draw: (Canvas) -> Unit) {
        val width = size.width.toInt()
        val height = size.height.toInt()
        when (target) {
            is Target.Gl -> {
                val (lent, name) = target.content
                val context = contextOf(lent)
                // egui has drawn since, and Skia remembers what it last set.
                context.resetGLAll()
                val format = FramebufferFormat.GR_GL_RGBA8
                BackendRenderTarget.makeGL(width, height, 0, STENCIL_BITS, name.toInt(), format)
                    .use { context.paint(it, SurfaceOrigin.BOTTOM_LEFT, draw) }
            }
            is Target.Vulkan -> {
                val (lent, image) = target.content
                BackendRenderTarget.makeVulkan(
                    width,
                    height,
                    image,
                    VK_IMAGE_TILING_OPTIMAL,
                    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                    VK_FORMAT_R8G8B8A8_UNORM,
                    USAGES,
                    sampleCnt = 1,
                    levelCnt = 1,
                )
                    .use { contextOf(lent).paint(it, SurfaceOrigin.TOP_LEFT, draw) }
            }
            is Target.Memory -> {
                val alpha = ColorAlphaType.PREMUL
                val pixels = ImageInfo(width, height, ColorType.RGBA_8888, alpha, ColorSpace.sRGB)
                Surface.makeRasterDirect(pixels, memory, pixels.minRowBytes).use { it.draw(draw) }
            }
        }
    }

    private fun contextOf(lent: UInt): DirectContext =
        checkNotNull(contexts[lent]) { "gallery lent no such context" }

    private fun DirectContext.paint(
        target: BackendRenderTarget,
        origin: SurfaceOrigin,
        draw: (Canvas) -> Unit,
    ) {
        val surface =
            Surface.makeFromBackendRenderTarget(
                this,
                target,
                origin,
                SurfaceColorFormat.RGBA_8888,
                ColorSpace.sRGB,
            )
        checkNotNull(surface) { "Skia can't draw into gallery's texture" }
        surface.use {
            try {
                it.draw(draw)
            } finally {
                // Skia keeps what was drawn ahead of a throw for its next flush,
                // when the texture can be gone: a driver crashes on that.
                flushAndSubmit(it)
            }
        }
    }

    private fun Surface.draw(draw: (Canvas) -> Unit) {
        canvas.clear(Color.TRANSPARENT)
        draw(canvas.asComposeCanvas())
    }
}
