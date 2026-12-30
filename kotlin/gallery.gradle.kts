// Compiles gallery's Kotlin side into the module this is applied to,
// with the module's own Kotlin and against its own Compose,
// and tells gallery what came of it.
//
// A script rather than a plugin with a build of its own:
// Gradle compiles it with the Kotlin it has,
// where a plugin's build would download another.

import groovy.json.JsonOutput
import java.io.ByteArrayOutputStream
import java.lang.module.ModuleDescriptor.Version
import java.security.MessageDigest

// Refuses versions gallery can't draw with,
// ahead of compiler errors in gallery's sources.
abstract class GalleryVersions : DefaultTask() {
    @get:Input abstract val compose: Property<String>

    // The version the module's toolchain asks for, if it names one.
    @get:Input @get:Optional
    abstract val java: Property<String>

    @TaskAction
    fun check() {
        val compose = compose.get()
        if (compose.isEmpty()) {
            throw GradleException(
                "gallery: this module does not depend on Compose, so it has nothing to draw",
            )
        }
        // The first with `FrameRecomposer` and the scene
        // functions gallery drives a frame with.
        val oldest = "1.13.0"
        if (Version.parse(compose) < Version.parse(oldest)) {
            throw GradleException(
                "gallery: this module's Compose is $compose; gallery needs $oldest or newer",
            )
        }
        val running = JavaVersion.current()
        if (running < JavaVersion.VERSION_17) {
            throw GradleException(
                "gallery: Gradle runs on Java $running, and gallery needs 17 or newer; " +
                    "`jdk` in gallery.toml is what gallery runs Gradle on",
            )
        }
        if (java.isPresent && java.get() != running.majorVersion) {
            throw GradleException(
                "gallery: this module's toolchain asks for Java ${java.get()}, " +
                    "and Gradle runs on Java $running: change one to match the other; " +
                    "`jdk` in gallery.toml is what gallery runs Gradle on",
            )
        }
    }
}

// Writes what gallery needs to load the module,
// once each `@Embed` is known to be drawable.
abstract class GalleryReport : DefaultTask() {
    // By absolute path, as the report holds them:
    // a module that moved needs another.
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.ABSOLUTE)
    abstract val runtime: ConfigurableFileCollection

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.ABSOLUTE)
    abstract val classes: ConfigurableFileCollection

    // What of `runtime` this build makes, and the next one overwrites.
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.ABSOLUTE)
    abstract val own: ConfigurableFileCollection

    @get:Input abstract val compose: Property<String>

    @get:OutputFile abstract val report: RegularFileProperty

    @get:Inject abstract val exec: ExecOperations

    @get:Inject abstract val archives: ArchiveOperations

    @get:Inject abstract val objects: ObjectFactory

    @TaskAction
    fun write() {
        val printed = ByteArrayOutputStream()
        exec.javaexec {
            classpath = runtime
            mainClass = "gallery.host.Index"
            args(paths(classes))
            standardOutput = printed
        }
        val found =
            mapOf(
                "classpath" to paths(runtime),
                "own" to paths(own),
                "facades" to printed.toString(Charsets.UTF_8).lines().filter { it.isNotEmpty() },
                "compose" to compose.get(),
                "resources" to resources(),
            )
        report.get().asFile.writeText(JsonOutput.toJson(found))
    }

    // All but the classes and what Kotlin and Gradle say of them,
    // by path, each as the digest of every file there.
    // Another project's are in the jar that Gradle hands over for it.
    private fun resources(): Map<String, String> {
        val found = sortedMapOf<String, String>()
        for (made in own.files.filter { it.exists() }) {
            val files =
                if (made.isDirectory) objects.fileTree().from(made) else archives.zipTree(made)
            val classes = listOf("**/*.class", "META-INF/*.kotlin_module", "META-INF/MANIFEST.MF")
            files.matching { exclude(classes) }.visit {
                if (!isDirectory) found.merge(path, digest(file), String::plus)
            }
        }
        return found
    }

    // Not by `HexFormat`: an older Java than its 17 has to
    // compile this script, for `GalleryVersions` to refuse it.
    private fun digest(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(file.readBytes())
        return digest.joinToString("") { "%02x".format(it) }
    }

    private fun paths(files: FileCollection) =
        files.files.filter { it.exists() }.map { it.absolutePath }
}

val kotlinPlugin =
    project.plugins.findPlugin("org.jetbrains.kotlin.jvm")
        ?: throw GradleException(
            "gallery: `$path` is no Kotlin/JVM module; apply this in one, " +
                "which can depend on a multiplatform library",
        )
// Not by its type, as a script applied
// to a module does not see the classes of its plugins.
val kotlinVersion = kotlinPlugin.javaClass.getMethod("getPluginVersion").invoke(kotlinPlugin)

val toolchain = the<JavaPluginExtension>().toolchain
val main = the<SourceSetContainer>()["main"]
val runtimeSources = buildscript.sourceFile!!.resolveSibling("runtime/src/main/kotlin")
val resolved = configurations[main.runtimeClasspathConfigurationName].incoming

(main.extensions["kotlin"] as SourceDirectorySet).srcDir(runtimeSources)

dependencies {
    // Compose brings a platform with the version to use.
    // This one only lets a module without Compose
    // get as far as being told that it has none.
    "implementation"("org.jetbrains.kotlinx:kotlinx-serialization-json") {
        version { prefer("1.7.3") }
    }
    // What reads Kotlin's metadata
    // has to be as new as the compiler that wrote it.
    "implementation"("org.jetbrains.kotlin:kotlin-metadata-jvm:$kotlinVersion")
    "kotlinCompilerPluginClasspathMain"(
        "org.jetbrains.kotlin:kotlin-serialization-compiler-plugin-embeddable:$kotlinVersion",
    )
    // What `DefaultArchitectureComponentsOwner` extends,
    // which Compose's `ui` publishes for the runtime alone.
    val owners = setOf("androidx.lifecycle", "androidx.navigationevent")
    val extended =
        resolved.artifactView {
            componentFilter { it is ModuleComponentIdentifier && it.group in owners }
        }
    "compileOnly"(extended.files)
}

// The version of Compose the module runs with,
// or the empty string when it has none.
val composeVersion =
    resolved
        .artifacts
        .resolvedArtifacts
        .map { artifacts ->
            artifacts
                .map { it.variant.owner }
                .filterIsInstance<ModuleComponentIdentifier>()
                .filter { it.group == "org.jetbrains.compose.ui" }
                .find { it.module == "ui" || it.module.startsWith("ui-desktop") }
                ?.version
                .orEmpty()
        }

val galleryVersions =
    tasks.register<GalleryVersions>("galleryVersions") {
        description = "Checks this module's Compose and JDK."
        compose = composeVersion
        java = toolchain.languageVersion.map { it.toString() }
    }

tasks.named("compileKotlin") { dependsOn(galleryVersions) }

tasks.register<GalleryReport>("galleryReport") {
    description = "Tells gallery where this module's composables are."
    runtime.from(main.runtimeClasspath)
    classes.from(main.output.classesDirs)
    val projects =
        resolved.artifactView { componentFilter { it is ProjectComponentIdentifier } }
    own.from(main.output, projects.files)
    compose = composeVersion
    val asked = providers.gradleProperty("gallery.report").map { File(it) }
    report = layout.file(asked).orElse(layout.buildDirectory.file("gallery/report.json"))
}
