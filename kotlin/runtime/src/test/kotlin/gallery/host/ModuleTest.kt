package gallery.host

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import demo.Build
import gallery.Embed
import gallery.wire.Classes
import gallery.wire.Moment
import gallery.wire.Reply
import gallery.wire.Request
import gallery.wire.Size
import kotlinx.serialization.json.Json
import java.io.File
import java.lang.ref.WeakReference
import java.nio.file.Files
import java.util.jar.JarEntry
import java.util.jar.JarOutputStream
import kotlin.io.path.createSymbolicLinkPointingTo
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.fail

@Embed("wide")
@Composable
fun Wide() = Box(Modifier.size(30.dp))

@Embed("tall")
@Composable
fun Tall() = Box(Modifier.size(70.dp))

class ModuleTest {
    init {
        waking = {}
    }

    // The build that gallery started on:
    // the tests' own classes and resources stand in for it.
    private val here = File(ModuleTest::class.java.protectionDomain.codeSource.location.toURI())
    private val resources =
        File(checkNotNull(javaClass.getResource("/messages.json")).toURI()).parentFile

    private val dir = createTempDirectory("module").toFile()

    @AfterTest
    fun clean() {
        // `File.deleteRecursively` would go through a link
        // and delete the classes that the tests run from.
        Files.walk(dir.toPath()).use { it.sorted(reverseOrder()).forEach(Files::delete) }
    }

    // `demo.Build` as a later build has it.
    private fun later(): ByteArray {
        val latin = Charsets.ISO_8859_1
        val compiled = here.resolve("demo/Build.class").readBytes().toString(latin)
        assertContains(compiled, "the first")
        return compiled.replace("the first", "the later").toByteArray(latin)
    }

    private fun OwnFirst.build() =
        loadClass("demo.Build").getDeclaredConstructor().newInstance().toString()

    private fun ask(request: Request): Reply {
        val asked = Json.encodeToString(Request.serializer(), request).encodeToByteArray()
        return Json.decodeFromString(Reply.serializer(), handle(asked, 0).decodeToString())
    }

    private fun compose(embed: String, stage: UInt): Reply =
        ask(Request.Compose(moment().copy(stage = stage, embed = embed)))

    private fun assertDrawn(side: UInt, reply: Reply) {
        if (reply is Reply.Failed) fail(reply.content.stack ?: reply.content.message)
        assertEquals(Size(side, side), assertIs<Reply.Composed>(reply).content.size)
    }

    @Test
    fun `a class is the later build's, and gallery's are what runs`() {
        val classes = dir.resolve("classes")
        classes.resolve("demo").mkdirs()
        classes.resolve("demo/Build.class").writeBytes(later())
        val jar = dir.resolve("module.jar")
        JarOutputStream(jar.outputStream()).use {
            it.putNextEntry(JarEntry("demo/Build.class"))
            it.write(later())
        }
        for (own in listOf(classes, jar)) {
            OwnFirst(listOf(own), listOf(here)).use { assertEquals("the later", it.build()) }
        }
        OwnFirst(listOf(here), listOf(here)).use { loader ->
            assertEquals("the first", loader.build())
            for (gallerys in listOf(Stage::class.java, Embed::class.java, Moment::class.java)) {
                assertSame(gallerys, loader.loadClass(gallerys.name))
            }
        }
    }

    @Test
    fun `what a later build has no more is not found`() {
        val link = dir.resolve("link").toPath().createSymbolicLinkPointingTo(here.toPath())
        OwnFirst(listOf(dir), listOf(link.toFile(), resources)).use { loader ->
            assertFailsWith<ClassNotFoundException> { loader.build() }
            assertNull(loader.getResource("messages.json"))
            assertEquals(emptyList(), loader.getResources("messages.json").toList())

            assertSame(Test::class.java, loader.loadClass(Test::class.java.name), "a library's")
            assertNotNull(loader.getResource("kotlin/test/AssertionsKt.class"), "a library's")
            assertNotNull(loader.getResource("java/lang/String.class"), "Java's")
        }
    }

    @Test
    fun `a resource is the module's own before another's`() {
        dir.resolve("messages.json").writeText("own")
        OwnFirst(listOf(dir), emptyList()).use { loader ->
            assertEquals("own", loader.getResource("messages.json")?.readText())
            assertEquals(2, loader.getResources("messages.json").toList().size)
            assertNull(loader.getResource("nowhere.json"))
        }
    }

    @Test
    fun `the first module's classes are those that a library finds by name`() {
        System.setProperty("gallery.facades", "demo.OfAModuleKt")
        try {
            val first = firstModule()
            assertEquals(setOf("of-a-module"), first.embeds.keys)
            assertSame(Build::class.java.classLoader, first.loader)
        } finally {
            System.clearProperty("gallery.facades")
        }
    }

    @Test
    fun `a reload is for the stages after it, and one that fails changes nothing`() {
        val own = listOf(here.path)
        val facade = "${ModuleTest::class.java.name}Kt"
        assertIs<Reply.Done>(ask(Request.Reload(Classes(own, listOf(facade)))))
        assertDrawn(30u, compose("wide", stage = 90u))

        val gone = Classes(own, listOf("demo.Gone"))
        val refused = assertIs<Reply.Failed>(ask(Request.Reload(gone)))
        assertContains(refused.content.message, "demo.Gone")
        assertDrawn(70u, compose("tall", stage = 91u))

        assertIs<Reply.Done>(ask(Request.Reload(Classes(emptyList(), emptyList()))))
        val none = assertIs<Reply.Failed>(compose("wide", stage = 92u)).content.message
        assertContains(none, "there are none")
        assertDrawn(30u, compose("wide", stage = 90u))
        for (stage in 90u..91u) assertIs<Reply.Done>(ask(Request.Forget(stage)))
    }

    @Test
    fun `a build that was replaced is let go with its last stage`() {
        fun replaced(): WeakReference<ClassLoader> {
            ask(Request.Reload(Classes(listOf(here.path), listOf("demo.OfAModuleKt"))))
            assertDrawn(50u, compose("of-a-module", stage = 93u))
            val loader = Thread.currentThread().contextClassLoader
            ask(Request.Reload(Classes(emptyList(), emptyList())))
            ask(Request.Forget(93u))
            return WeakReference(loader)
        }
        // Skiko and AWT each start a thread as they are first used,
        // which keeps the class loader of then: gallery's first build.
        replaced()
        assertGone(replaced())
    }
}
