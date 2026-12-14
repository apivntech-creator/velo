import java.util.Properties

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
val generatedJniDir = layout.buildDirectory.dir("generated/jniLibs")

android {
    namespace = "vn.velo.trail"
    compileSdk = 35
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

    sourceSets {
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
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test:rules:1.6.1")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.6.1")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.3.0")
}
