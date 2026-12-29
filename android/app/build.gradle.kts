import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.detekt)
}

/**
 * Copia as fixtures versionadas (docs/qa/android/fixtures) para assets do androidTest.
 * Tarefa tipada: o AGP recebe a dependÃªncia pelo addGeneratedSourceDirectory, sem depender de
 * saÃ­das de outro projeto (core) que o lint do androidTest nÃ£o enxerga.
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
        versionCode = 4030000
        versionName = "0.4.3"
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

    // Assinatura de release: propriedades/variÃ¡veis de ambiente ANDROID_KEYSTORE_* (CI) ou
    // android/key.properties (local, fora do git). Sem eles o APK de release sai sem assinatura;
    // nunca cai na chave de debug.
    val releaseKeystorePath = (
        project.findProperty("ANDROID_KEYSTORE_PATH") as? String
            ?: System.getenv("ANDROID_KEYSTORE_PATH")
            ?: ""
        ).trim()
    val releaseKeystorePassword = (
        project.findProperty("ANDROID_KEYSTORE_PASSWORD") as? String
            ?: System.getenv("ANDROID_KEYSTORE_PASSWORD")
            ?: ""
        ).trim()
    val releaseKeyAlias = (
        project.findProperty("ANDROID_KEY_ALIAS") as? String
            ?: System.getenv("ANDROID_KEY_ALIAS")
            ?: ""
        ).trim()
    val releaseKeyPassword = (
        project.findProperty("ANDROID_KEY_PASSWORD") as? String
            ?: System.getenv("ANDROID_KEY_PASSWORD")
            ?: ""
        ).trim()
    val hasEnvReleaseSigning = releaseKeystorePath.isNotEmpty() &&
        releaseKeystorePassword.isNotEmpty() &&
        releaseKeyAlias.isNotEmpty() &&
        releaseKeyPassword.isNotEmpty()
    val releaseKey = rootProject.file("key.properties")

    signingConfigs {
        when {
            hasEnvReleaseSigning -> {
                create("release") {
                    storeFile = file(releaseKeystorePath)
                    storePassword = releaseKeystorePassword
                    keyAlias = releaseKeyAlias
                    keyPassword = releaseKeyPassword
                }
            }
            releaseKey.isFile -> {
                create("release") {
                    val props = Properties().apply { releaseKey.inputStream().use { load(it) } }
                    storeFile = rootProject.file(props.getProperty("storeFile"))
                    storePassword = props.getProperty("storePassword")
                    keyAlias = props.getProperty("keyAlias")
                    keyPassword = props.getProperty("keyPassword")
                }
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.findByName("release")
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

    packaging {
        resources {
            excludes += setOf(
                "com/knuddels/jtokkit/p50k_base.tiktoken",
                "com/knuddels/jtokkit/r50k_base.tiktoken",
            )
        }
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
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.navigation.compose)
    // Donos de Ã¡rvore de views para a janela do balÃ£o (setViewTree*Owner), sem reflexÃ£o.
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.activity)
    implementation(libs.androidx.savedstate)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.kotlinx.coroutines.android)
    implementation(project(":core"))
    implementation(project(":codex"))
    implementation(libs.okhttp)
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

detekt {
    buildUponDefaultConfig = true
    allRules = false
    parallel = true
    config.setFrom(rootProject.file("config/detekt/detekt.yml"))
    baseline = file("detekt-baseline.xml")
}

tasks.withType<io.gitlab.arturbosch.detekt.Detekt>().configureEach {
    jvmTarget = "17"
    reports {
        html.required.set(true)
        xml.required.set(true)
        sarif.required.set(true)
    }
}

tasks.withType<io.gitlab.arturbosch.detekt.DetektCreateBaselineTask>().configureEach {
    jvmTarget = "17"
}
