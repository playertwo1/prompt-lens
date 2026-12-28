plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.detekt)
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

// Fixtures versionadas em docs/qa/android/fixtures, copiadas (nunca duplicadas) para um diretório de
// build que serve de resource no JVM e de asset no androidTest do :app.
val sharedFixturesDir = layout.buildDirectory.dir("generated/sharedFixtures")

val copySharedFixtures by tasks.registering(Copy::class) {
    from(rootProject.projectDir.parentFile.resolve("docs/qa/android/fixtures"))
    include("*.json")
    into(sharedFixturesDir.map { it.dir("fixtures") })
}

sourceSets {
    test {
        kotlin.srcDir("src/sharedFixtureTest/kotlin")
        resources.srcDir(sharedFixturesDir)
    }
}

tasks.named("processTestResources") {
    dependsOn(copySharedFixtures)
}

dependencies {
    implementation(libs.jtokkit)
    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.serialization.json)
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
