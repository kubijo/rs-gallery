import org.gradle.api.tasks.testing.logging.TestExceptionFormat
import org.gradle.api.tasks.testing.logging.TestLogEvent

plugins {
    alias(libs.plugins.kotlin)
    alias(libs.plugins.compose)
}

// gallery's Kotlin side, from the checkout
// cargo builds this catalog's Rust half with.
val metadata = providers.exec {
    val manifest = rootDir.resolveSibling("Cargo.toml")
    commandLine("cargo", "metadata", "--format-version=1", "--manifest-path=$manifest")
}
val found = groovy.json.JsonSlurper().parseText(metadata.standardOutput.asText.get()) as Map<*, *>
val gallery =
    (found["packages"] as List<*>).map { it as Map<*, *> }.single { it["name"] == "gallery" }

apply(from = File(gallery["manifest_path"] as String).resolveSibling("kotlin/gallery.gradle.kts"))

dependencies {
    val arm = System.getProperty("os.arch") == "aarch64"
    val mac = System.getProperty("os.name").startsWith("Mac")
    implementation(
        if (mac) {
            libs.compose.macos.arm64
        } else if (arm) {
            libs.compose.linux.arm64
        } else {
            libs.compose.linux.x64
        },
    )

    testImplementation(kotlin("test"))
    testImplementation(libs.junit)
    testRuntimeOnly(libs.junit.launcher)
}

kotlin.compilerOptions.allWarningsAsErrors = true

providers.environmentVariable("GALLERY_KOTLIN_TESTS").orNull?.let { tests ->
    // The libraries that gallery's script has its sources
    // compiled against, for the tests too.
    configurations.testCompileOnly { extendsFrom(configurations.compileOnly.get()) }
    sourceSets.test {
        kotlin.srcDir("$tests/kotlin")
        resources.srcDir("$tests/resources")
    }
}

tasks.test {
    useJUnitPlatform()
    // As gallery's own JVM is. One with a display
    // reads the clipboard of whoever runs the tests.
    systemProperty("java.awt.headless", "true")
    // Skiko loads a native library, of which Java 24 and later warn.
    jvmArgs("--enable-native-access=ALL-UNNAMED")
    // Under `--quiet` a failure is otherwise
    // only a link to an HTML report.
    testLogging.quiet {
        events(TestLogEvent.FAILED)
        exceptionFormat = TestExceptionFormat.FULL
    }
}
