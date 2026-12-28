package gallery.host

import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.platform.Typeface
import org.jetbrains.skia.Data
import org.jetbrains.skia.FontMgr
import org.jetbrains.skia.Typeface as SkTypeface

// gallery's own fonts, for text whose component names none:
// Noto Sans, and Hack under Noto Sans Mono's name.
//
// Compose on Linux looks for the default and the monospace
// family by these names among the fonts a resolver was given,
// before the system's, so text comes out
// the same on every machine.
internal object Fonts {
    private var families = emptyList<FontFamily>()

    fun load(sans: ByteArray, mono: ByteArray) {
        families = listOf(family(sans, "Noto Sans"), family(mono, "Noto Sans Mono"))
    }

    private fun family(font: ByteArray, name: String): FontFamily {
        val typeface: SkTypeface? =
            Data.makeFromBytes(font).use { FontMgr.default.makeFromData(it) }
        return FontFamily(
            Typeface(checkNotNull(typeface) { "gallery's font for $name can't be read" }, name),
        )
    }

    fun register(resolver: FontFamily.Resolver) {
        families.forEach { resolver.resolve(it) }
    }
}
