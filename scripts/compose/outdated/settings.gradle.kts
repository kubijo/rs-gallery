dependencyResolutionManagement {
    repositories {
        mavenCentral()
        google()
    }
    versionCatalogs { create("libs") { from(files("../ui/gradle/libs.versions.toml")) } }
}

rootProject.name = "outdated"
