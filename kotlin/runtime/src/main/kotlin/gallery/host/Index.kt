package gallery.host

import java.io.File
import kotlin.system.exitProcess

// What a class file that uses the annotation holds,
// so that no other has to be loaded.
private const val MARK = "Lgallery/Embed;"

// Prints the classes with something marked `@Embed`
// in the directories given, one to a line.
//
// Fails for a composable no scene could draw,
// and so fails the module's build.
internal object Index {
    @JvmStatic
    fun main(directories: Array<String>) {
        try {
            val found =
                directories
                    .flatMap { facades(File(it)) }
                    .map { it to embedsIn(it) }
                    .filter { it.second.isNotEmpty() }
            val ids = found.flatMap { it.second }.map { it.id }
            val twice = ids.find { id -> ids.count { it == id } > 1 }
            require(twice == null) { "more than one composable is marked `@Embed(\"$twice\")`" }
            // As UTF-8, where `println` goes by the system's encoding.
            System.out.write(found.joinToString("\n") { it.first.name }.encodeToByteArray())
            System.out.flush()
        } catch (refused: IllegalArgumentException) {
            System.err.println(refused.message)
            exitProcess(1)
        }
    }

    private fun facades(directory: File): List<Class<*>> = directory
        .walk()
        .filter {
            it.extension == "class" && MARK in it.readBytes().toString(Charsets.ISO_8859_1)
        }
        .map {
            it.relativeTo(directory)
                .path
                .removeSuffix(".class")
                .replace(File.separatorChar, '.')
        }
        .sorted()
        .map { Class.forName(it, false, javaClass.classLoader) }
        .toList()
}
