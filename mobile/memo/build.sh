#!/bin/sh
# Glasslet Memo for Android. NDK r30+ (Skia's libc++), JDK 21.
# needs r30's libc++ (r29 fails at dlopen: std::__ndk1::__hash_memory).
set -e
cd "$(dirname "$0")/rust"
export JAVA_HOME=${JAVA_HOME_21:-/usr/lib/jvm/java-21-openjdk-amd64}
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}
# Slint's Java helper uses API 33 classes (OnBackInvokedCallback).
export ANDROID_JAR=$ANDROID_HOME/platforms/android-36/android.jar
cargo ndk -t arm64-v8a -t x86_64 -P 30 -o ../android/app/src/main/jniLibs build --release
# The release key (MOBILE-DESIGN D14): MY_JKS_* from QCalc's .env, read into
# the environment for Gradle only, never printed. Without it, a debug build.
if [ -f "$HOME/work/qcalc/.env" ]; then
    set -a
    . "$HOME/work/qcalc/.env"
    set +a
fi
cd ../android && ./gradlew -q assembleRelease
ls -l app/build/outputs/apk/release/app-release.apk
