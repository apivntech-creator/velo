import java.util.Properties
import java.security.MessageDigest
import java.security.DigestInputStream

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val signingPropsFile = rootProject.file("keystore/signing.properties")
val signingProps = Properties().apply {
    if (signingPropsFile.exists()) {
        signingPropsFile.inputStream().use { load(it) }
    }
}

val veloAbiProp = (project.findProperty("veloAbi") as String?) ?: "arm64-v8a"
// Opt-in for local debug builds only. Do not add country bytes to source control.
val offlineAtlas = providers.gradleProperty("veloAtlas").orNull?.let { rootProject.file(it) }
val atlasDir = layout.buildDirectory.dir("generated/veloAtlas")
val prepareAtlas = tasks.register("prepareVeloAtlas") {
    if (offlineAtlas != null) {
        val input = offlineAtlas
        inputs.file(input)
        outputs.dir(atlasDir)
        doLast {
            check(input.length() == 262719909L) { "Atlas length mismatch" }
            val digest = MessageDigest.getInstance("SHA-256")
            val output = atlasDir.get().file("regional/Velo-VietNam.velo").asFile
            output.parentFile.mkdirs()
            DigestInputStream(input.inputStream(), digest).use { src ->
                output.outputStream().use { dst -> src.copyTo(dst, 128 * 1024) }
            }
            val hash = digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
            check(hash == "ba45eb58ef90ce8832a95aaa591ef38d645f001b3700dfeacadbae58e3afa484") {
                "The selected atlas does not match the verified road edition"
            }
        }
    }
}

if (offlineAtlas != null) {
    tasks.matching { it.name == "preDebugBuild" || it.name == "mergeDebugAssets" }
        .configureEach { dependsOn(prepareAtlas) }
}

val generatedJniDir = layout.buildDirectory.dir("generated/jniLibs")

android {
    namespace = "vn.velo.trail"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "vn.velo.trail.preview"
        minSdk = 26
        targetSdk = 35
        versionCode = 5
        versionName = "0.5.0-neon"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    signingConfigs {
        create("release") {
            val sf = signingProps.getProperty("storeFile")
            if (sf != null) {
                storeFile = file(sf)
                storePassword = signingProps.getProperty("storePassword")
                keyAlias = signingProps.getProperty("keyAlias")
                keyPassword = signingProps.getProperty("keyPassword")
            }
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".regions"
            versionNameSuffix = if (offlineAtlas == null) "-regions.2" else "-regions.3-all"
            ndk {
                abiFilters.clear()
                abiFilters.addAll(veloAbiProp.split(",").map { it.trim() }.filter { it.isNotEmpty() })
            }
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            ndk {
                abiFilters.clear()
                abiFilters.add("arm64-v8a")
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    androidResources {
        noCompress += "velo"
    }

    sourceSets {
        if (offlineAtlas != null) {
            getByName("debug").assets.srcDir(atlasDir.get().asFile)
        }
        getByName("main") {
            jniLibs.srcDir(generatedJniDir)
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
        resources {
            excludes += setOf(
                "META-INF/LICENSE*",
                "META-INF/NOTICE*",
                "META-INF/*.kotlin_module"
            )
        }
    }

    lint {
        abortOnError = true
        warningsAsErrors = false
        checkReleaseBuilds = true
    }
}

val buildRustJni by tasks.registering {
    group = "build"
    description = "Compile velo-android Rust JNI library via cargo-ndk"
    val outDir = generatedJniDir.get().asFile
    val rootDirFile = rootProject.projectDir
    val isReleaseTask = gradle.startParameter.taskNames.any {
        it.contains("Release", ignoreCase = true)
    }
    val abis = if (isReleaseTask) listOf("arm64-v8a") else veloAbiProp.split(",").map { it.trim() }.filter { it.isNotEmpty() }

    inputs.files(fileTree(rootProject.file("crates")) {
        include("**/*.rs", "**/Cargo.toml")
    })
    inputs.file(rootProject.file("Cargo.lock"))
    outputs.dir(outDir)

    doLast {
        outDir.mkdirs()
        val args = mutableListOf("ndk")
        for (abi in abis) {
            args.add("-t")
            args.add(abi)
        }
        args.addAll(listOf("-o", outDir.absolutePath, "build", "-p", "velo-android", "--release", "--locked"))

        val proc = ProcessBuilder(listOf("cargo") + args)
            .directory(rootDirFile)
            .inheritIO()
            .start()
        val code = proc.waitFor()
        if (code != 0) {
            throw GradleException("cargo ndk failed with exit code $code")
        }

        // Preserve unstripped symbols privately and strip packaged .so
        val ndkHome = System.getenv("ANDROID_NDK_HOME")
            ?: "${System.getenv("LOCALAPPDATA")}\\Android\\Sdk\\ndk\\28.2.13676358"
        val llvmStrip = file("$ndkHome/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-strip.exe")
        for (abi in abis) {
            val soFile = file("${outDir.absolutePath}/$abi/libvelo_android.so")
            if (soFile.exists()) {
                val symDir = rootProject.file("build-symbols/$abi")
                symDir.mkdirs()
                soFile.copyTo(file("${symDir.absolutePath}/libvelo_android.so"), overwrite = true)
                if (llvmStrip.exists()) {
                    val sp = ProcessBuilder(llvmStrip.absolutePath, "--strip-unneeded", soFile.absolutePath)
                        .inheritIO()
                        .start()
                    sp.waitFor()
                }
            }
        }
    }
}

tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("JniLibFolders")) {
        dependsOn(buildRustJni)
    }
}

dependencies {
    implementation("org.maplibre.gl:android-sdk-opengl:13.8.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.recyclerview:recyclerview:1.4.0")
    implementation("androidx.activity:activity-ktx:1.10.1")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test:rules:1.6.1")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.6.1")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.3.0")
}

// Upgrade only the independent local preview, not the release package.
androidComponents {
    onVariants(selector().withBuildType("debug")) { variant ->
        variant.outputs.forEach { it.versionCode.set(if (offlineAtlas == null) 6 else 7) }
    }
}

// Optional host-JNI test of the document picker and Android navigation card.
if (System.getenv("VELO_TEST_ARCHIVE") != null) {
    android.sourceSets.getByName("test").java.srcDir("src/regionalTest/java")
    android.testOptions.unitTests.isIncludeAndroidResources = true
    dependencies { testImplementation("org.robolectric:robolectric:4.16") }
    tasks.withType<Test>().configureEach {
        systemProperty("velo.expectEmbedded", (offlineAtlas != null).toString())
        systemProperty("java.library.path", requireNotNull(System.getenv("VELO_HOST_JNI")))
        System.getenv("VELO_ROBO_JARS")?.let {
            systemProperty("robolectric.dependency.dir", it)
            systemProperty("robolectric.offline", "true")
        }
    }
}
