import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

/**
 * Copia as fixtures versionadas (docs/qa/android/fixtures) para assets do androidTest.
 * Tarefa tipada: o AGP recebe a dependência pelo addGeneratedSourceDirectory, sem depender de
 * saídas de outro projeto (core) que o lint do androidTest não enxerga.
 */
abstract class CopyFixturesAssets : DefaultTask() {
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val fixtures: DirectoryProperty

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        val target = outputDir.get().asFile.resolve("fixtures")
        target.deleteRecursively()
        target.mkdirs()
        fixtures.get().asFile.listFiles { file -> file.name.endsWith(".json") }.orEmpty().forEach { file ->
            file.copyTo(target.resolve(file.name), overwrite = true)
        }
    }
}

android {
    namespace = "io.github.playertwo1.promptlens"
    compileSdk = 37

    defaultConfig {
        applicationId = "io.github.playertwo1.promptlens"
        minSdk = 26
        targetSdk = 37
        versionCode = 3060000
        versionName = "0.3.6"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"

        val githubOAuthClientId = (
            project.findProperty("GITHUB_OAUTH_CLIENT_ID") as? String
                ?: System.getenv("GITHUB_OAUTH_CLIENT_ID")
                ?: ""
            ).trim()
        val escapedGithubOAuthClientId = githubOAuthClientId
            .replace("\\", "\\\\")
            .replace("\"", "\\\"")
        buildConfigField("String", "GITHUB_OAUTH_CLIENT_ID", "\"$escapedGithubOAuthClientId\"")
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.getByName("debug")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    sourceSets {
        getByName("androidTest") {
            kotlin.srcDir("../core/src/sharedFixtureTest/kotlin")
        }
    }
}

androidComponents {
    onVariants { variant ->
        variant.androidTest?.let { androidTest ->
            val taskName = "copy${variant.name.replaceFirstChar { it.uppercase() }}AndroidTestFixtures"
            val copyFixtures = tasks.register<CopyFixturesAssets>(taskName) {
                fixtures.set(rootProject.projectDir.parentFile.resolve("docs/qa/android/fixtures"))
                outputDir.set(project.layout.buildDirectory.dir("generated/androidTestFixtures/${variant.name}"))
            }
            androidTest.sources.assets?.addGeneratedSourceDirectory(copyFixtures, CopyFixturesAssets::outputDir)
        }
    }
}

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material3.windowsize)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.savedstate.compose)
    // Donos de árvore de views para a janela do balão (setViewTree*Owner), sem reflexão.
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.activity)
    implementation(libs.androidx.savedstate)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.kotlinx.coroutines.android)
    implementation(project(":core"))
    implementation(project(":codex"))
    implementation(libs.okhttp)
    implementation(libs.oauth.core)
    implementation(libs.play.services.auth)

    debugImplementation(libs.androidx.compose.ui.tooling)
    debugImplementation(libs.androidx.compose.ui.test.manifest)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(libs.okhttp.mockwebserver)

    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    androidTestImplementation(libs.okhttp.mockwebserver)
    androidTestImplementation(libs.androidx.test.uiautomator)
    androidTestImplementation(testFixtures(project(":codex")))
}
