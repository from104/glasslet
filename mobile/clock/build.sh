#!/bin/sh
# Glasslet Clock for Android. NDK r30+ (Skia's libc++), JDK 21.
# needs r30's libc++ (r29 fails at dlopen: std::__ndk1::__hash_memory).
set -e
cd "$(dirname "$0")/rust"
export JAVA_HOME=${JAVA_HOME_21:-/usr/lib/jvm/java-21-openjdk-amd64}
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}
# Slint's Java helper uses API 33 classes (OnBackInvokedCallback).
export ANDROID_JAR=$ANDROID_HOME/platforms/android-36/android.jar
# Named, or the Slint backend's build picks one and warns.
export ANDROID_BUILD_TOOLS_VERSION=${ANDROID_BUILD_TOOLS_VERSION:-36.0.0}
cargo ndk -t arm64-v8a -t x86_64 -P 30 -o ../android/app/src/main/jniLibs build --release
# The release key (MOBILE-DESIGN D14): MY_JKS_* from QCalc's .env, read into
# the environment for Gradle only, never printed. Without it, a debug build.
# Only the four MY_JKS_* lines are taken (no other secret, no shell code).
set +x
if [ -f "$HOME/work/qcalc/.env" ]; then
    while IFS='=' read -r k v; do
        case "$k" in
            MY_JKS_KEY_FILE|MY_JKS_STORE_PASSWORD|MY_JKS_KEY_ALIAS|MY_JKS_KEY_PASSWORD)
                v=${v%\"}; v=${v#\"}; v=${v%\'}; v=${v#\'}
                export "$k=$v" ;;
        esac
    done < "$HOME/work/qcalc/.env"
fi
# No daemon: it would keep the passwords in its environment for hours.
cd ../android && ./gradlew -q --no-daemon assembleRelease
ls -l app/build/outputs/apk/release/app-release.apk
