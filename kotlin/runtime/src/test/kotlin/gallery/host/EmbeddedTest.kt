package gallery.host

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import gallery.Embed
import gallery.wire.Arg
import gallery.wire.Event
import gallery.wire.Value
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertSame

enum class Tone {
    Calm,
    Loud,
}

@Embed("all")
@Composable
fun All(
    flag: Boolean,
    whole: Int,
    wide: Long,
    real: Float,
    precise: Double,
    text: String,
    color: Color,
    tone: Tone,
    maybe: Color? = null,
    gap: Dp = 4.dp,
    onTone: (Tone, Color) -> Unit,
    content: @Composable () -> Unit = {},
) = Box(Modifier) { content() }

@Embed("few")
@Composable
fun Few(onGone: ((Int) -> Unit)? = null) = Box(Modifier) { onGone?.invoke(0) }

private var received = emptyList<Int>()

@Embed("many")
@Composable
fun Many(
    p0: Int = 0,
    p1: Int = 1,
    p2: Int = 2,
    p3: Int = 3,
    p4: Int = 4,
    p5: Int = 5,
    p6: Int = 6,
    p7: Int = 7,
    p8: Int = 8,
    p9: Int = 9,
    p10: Int = 10,
    p11: Int = 11,
    p12: Int = 12,
    p13: Int = 13,
    p14: Int = 14,
    p15: Int = 15,
    p16: Int = 16,
    p17: Int = 17,
    p18: Int = 18,
    p19: Int = 19,
    p20: Int = 20,
    p21: Int = 21,
    p22: Int = 22,
    p23: Int = 23,
    p24: Int = 24,
    p25: Int = 25,
    p26: Int = 26,
    p27: Int = 27,
    p28: Int = 28,
    p29: Int = 29,
    p30: Int = 30,
    p31: Int = 31,
    p32: Int = 32,
) {
    received =
        listOf(p0, p1, p2, p3, p4, p5, p6, p7, p8, p9, p10, p11, p12, p13, p14, p15, p16) +
        listOf(p17, p18, p19, p20, p21, p22, p23, p24, p25, p26, p27, p28, p29, p30, p31, p32)
}

class EmbeddedTest {
    private val embeds = embedsBeside(this)
    private val all = embeds.getValue("all")
    private val few = embeds.getValue("few")
    private val many = embeds.getValue("many")
    private val told = mutableListOf<Event>()
    private val listeners = all.listeners(told::add)
    private val args =
        listOf(
            Arg("flag", Value.Flag(true)),
            Arg("whole", Value.Whole(3)),
            Arg("wide", Value.Wide(Long.MAX_VALUE)),
            Arg("real", Value.Real(Float.NaN.toRawBits())),
            Arg("precise", Value.Precise(0.25.toRawBits())),
            Arg("text", Value.Text("hello")),
            Arg("color", Value.Colour(0xFF6C9CD8u)),
            Arg("tone", Value.Text("Loud")),
        )

    @Test
    fun `each parameter gets its value as the JVM takes it`() {
        val color = Color(0xFF6C9CD8)
        val bound = all.bind(args + Arg("maybe", Value.Colour(0xFF6C9CD8u)), listeners)
        val given =
            listOf(
                true,
                3,
                Long.MAX_VALUE,
                Float.NaN,
                0.25,
                "hello",
                color.value.toLong(),
                Tone.Loud,
                color,
            )
        assertEquals(given, bound.take(given.size))
        assertNull(bound[9], "`gap` is left to its default")
        assertNull(bound[11], "`content` is left to its default")
    }

    @Test
    fun `a callback is left to its default only when the scene says so`() {
        val gone = Arg("onGone", Value.Default)
        assertNotNull(few.bind(emptyList(), few.listeners(told::add)).single())
        assertNull(few.bind(listOf(gone), few.listeners(told::add)).single())
    }

    @Test
    fun `however many parameters there are, each gets its own`() {
        Stage(all, moment(args = args)) {}.use { it.compose(moment(args = args)) }
        val given = listOf(0, 9, 10, 30, 31, 32)
        val args = given.map { Arg("p$it", Value.Whole(-it - 1)) }
        Stage(many, moment(args = args)) {}.use { it.compose(moment(args = args)) }
        assertEquals(List(33) { if (it in given) -it - 1 else it }, received)
    }

    @Test
    fun `a callback tells the scene what it was called with`() {
        assertEquals(listOf("onTone"), all.callbacks)
        @Suppress("UNCHECKED_CAST")
        val onTone = all.bind(args, listeners)[10] as (Tone, Color) -> Unit
        onTone(Tone.Calm, Color.White)
        assertEquals(
            listOf(Event("onTone", listOf(Value.Text("Calm"), Value.Colour(0xFFFFFFFFu)))),
            told,
        )
        assertSame(
            onTone,
            all.bind(args, listeners)[10],
            "or every frame would recompose what takes it",
        )
    }

    @Test
    fun `an argument that is wrong is refused by what the composable takes`() {
        fun refusal(args: List<Arg>) =
            assertFailsWith<IllegalArgumentException> { all.bind(args, listeners) }.message
        val takes =
            "it takes flag: Boolean, whole: Int, wide: Long, real: Float, precise: Double, " +
                "text: String, color: Color, tone: Tone, maybe: Color? = …, gap: Dp = …, " +
                "onTone: (Tone, Color) -> Unit, content: () -> Unit = …"
        assertEquals("`all` takes no `lable`; $takes", refusal(args + Arg("lable", Value.Text(""))))
        assertEquals("`all` needs `flag`; $takes", refusal(args.drop(1)))
        assertEquals(
            "`whole` of `all` is of type Int, and the scene gave it the Float 3.0",
            refusal(args + Arg("whole", Value.Real(3f.toRawBits()))),
        )
        assertEquals(
            "`gap` of `all` is of type Dp, which no scene can give: leave it out",
            refusal(args + Arg("gap", Value.Text("4"))),
        )
        assertEquals(
            "Tone has no `loud`; it has Calm, Loud",
            refusal(args + Arg("tone", Value.Text("loud"))),
        )
    }

    @Test
    fun `a function no scene could draw is refused by what stands in the way`() {
        fun refusal(facade: String): String? {
            val found = Class.forName("gallery.host.$facade")
            return assertFailsWith<IllegalArgumentException> { embedsIn(found) }.message
        }
        assertEquals(
            "`needy` needs `gap: Dp`, `content: () -> Unit`, `allows: (Int) -> Boolean`, " +
                "`onPick: (String?) -> Unit`, `onDrag: (Int, Int, Int) -> Unit`, " +
                "which no scene can give: declare a default for each",
            refusal("RefusedKt"),
        )
        assertEquals(
            "`nested` is in gallery.host.Nested: only a function at a file's top level can be `@Embed`",
            refusal("Nested"),
        )
        assertEquals("`plain` is not `@Composable`", refusal("PlainKt"))
        assertEquals(
            "`overloaded` marks one of 2 functions called `Overloaded`: rename the function",
            refusal("OverloadedKt"),
        )
    }
}
