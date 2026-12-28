// Which of the demo's versions have a newer release,
// as the JSON `cargo outdated` prints.
import groovy.json.JsonOutput

val release = Regex("""\d+(\.\d+)*""")

fun newest(module: String): String {
    val asked = configurations.detachedConfiguration(dependencies.create("$module:+"))
    asked.isTransitive = false
    asked.resolutionStrategy {
        cacheDynamicVersionsFor(0, "seconds")
        componentSelection.all {
            if (!release.matches(candidate.version)) reject("not a release")
        }
    }
    return when (val found = asked.incoming.resolutionResult.allDependencies.single()) {
        is ResolvedDependencyResult -> found.selected.moduleVersion!!.version
        is UnresolvedDependencyResult -> throw found.failure
        else -> error("no version of $module")
    }
}

tasks.register("outdated") {
    val catalog = versionCatalogs.named("libs")
    val libraries =
        catalog.libraryAliases
            .map { catalog.findLibrary(it).get().get() }
            .associate { it.module.toString() to it.versionConstraint.requiredVersion }
    val plugins =
        catalog.pluginAliases
            .map { catalog.findPlugin(it).get().get() }
            .associate {
                "${it.pluginId}:${it.pluginId}.gradle.plugin" to it.version.requiredVersion
            }
    doLast {
        val updates =
            (libraries + plugins)
                .map { (module, pinned) ->
                    // A version catalog pins exactly,
                    // so no update is ever a compatible one.
                    mapOf(
                        "name" to module,
                        "project" to pinned,
                        "latest" to newest(module),
                        "compat" to "---",
                    )
                }
                .filter { it["project"] != it["latest"] }
        println(JsonOutput.toJson(mapOf("dependencies" to updates)))
    }
}
