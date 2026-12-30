package gallery.host

import gallery.wire.Classes
import java.io.File
import java.net.URI
import java.net.URL
import java.net.URLClassLoader
import java.util.Collections
import java.util.Enumeration

// The catalog's module as one build of it came out:
// its classes, and the composables marked `@Embed` in them.
//
// Its loader is never closed, only let go:
// what a stage left running may still load a class.
internal class Module(val loader: ClassLoader, facades: List<String>) {
    constructor(
        classes: Classes,
    ) : this(OwnFirst(classes.own.map(::File), startedOn.map(::File)), classes.facades)

    // Not by `Class.forName`, which would
    // run what is at the top level of each file.
    val embeds: Map<String, Embedded> =
        facades.flatMap { embedsIn(loader.loadClass(it)) }.associateBy { it.id }
}

// The one gallery started on, with the class loader of all the rest:
// a library that looks up a class of it finds the one that is drawn.
internal fun firstModule() = Module(Module::class.java.classLoader, listed("gallery.facades", ","))

// Finds a class in `own` first, where Java asks the parent first:
// that one has the build gallery started on, and keeps it.
// What is only there was deleted since, and isn't found.
//
// All but gallery's own, compiled into the module too:
// those are what is running.
internal class OwnFirst(own: List<File>, startedOn: List<File>) :
    URLClassLoader(
        own.map { it.toURI().toURL() }.toTypedArray(),
        OwnFirst::class.java.classLoader,
    ) {
    // Without symlinks, as Java spells the classpath.
    private val startedOn = startedOn.map { it.canonicalFile.toPath() }

    override fun loadClass(name: String, resolve: Boolean): Class<*> =
        synchronized(getClassLoadingLock(name)) {
            val file = name.replace('.', '/') + ".class"
            findLoadedClass(name)
                ?: when {
                    isGallerys(name) -> super.loadClass(name, resolve)
                    findResource(file) != null -> findClass(name)
                    parent.getResource(file)?.isReplaced() == true ->
                        throw ClassNotFoundException(name)
                    else -> super.loadClass(name, resolve)
                }
        }

    override fun getResource(name: String): URL? = findResource(name) ?: others(name).firstOrNull()

    override fun getResources(name: String): Enumeration<URL> =
        Collections.enumeration((findResources(name).asSequence() + others(name)).toList())

    private fun others(name: String): Sequence<URL> =
        parent.getResources(name).asSequence().filterNot { it.isReplaced() }

    // `file:/dir/name`, or `jar:file:/of.jar!/name`.
    private fun URL.isReplaced(): Boolean {
        val file = URI(toString().removePrefix("jar:").substringBefore("!/"))
        if (file.scheme != "file") return false
        val path = File(file.path).toPath()
        return startedOn.any { path.startsWith(it) }
    }

    private fun isGallerys(name: String) =
        name == "gallery.Embed" || name.startsWith("gallery.host.") ||
            name.startsWith("gallery.wire.")
}
