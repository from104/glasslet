#!/bin/sh
# warnings.sh [--no-mobile] [--no-windows]: the warning sweep of DEVELOP.md
# "경고" (DEVELOP-en.md "Warnings"). Prints each warning line once and ends
# with "warnings: N". Exit status 1 when N > 0 or a build fails.
root=$(cd "$(dirname "$0")/.." && pwd)
log=$(mktemp)
fail=0
run() {
  echo ">> $*" >&2
  "$@" >>"$log" 2>&1 || { echo "FAILED: $*" >&2; fail=1; }
}
cd "$root" || exit 2
run cargo clippy --workspace --all-targets
for app in calc memo day todo clock cli; do
  run cargo check -p "glasslet-$app" --all-targets
done
case " $* " in *" --no-windows "*) ;; *)
  run cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu ;;
esac
case " $* " in *" --no-mobile "*) ;; *)
  export JAVA_HOME=${JAVA_HOME:-/usr/lib/jvm/java-21-openjdk-amd64}
  export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
  export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}
  export ANDROID_JAR=${ANDROID_JAR:-$ANDROID_HOME/platforms/android-36/android.jar}
  # Named, or the Slint backend's build picks one and warns.
  export ANDROID_BUILD_TOOLS_VERSION=${ANDROID_BUILD_TOOLS_VERSION:-36.0.0}
  for d in mobile/*/rust; do
    # spike0 is a throwaway.
    case $d in mobile/spike0/rust) continue ;; esac
    (cd "$d" && cargo ndk -t arm64-v8a -P 30 clippy --all-targets) >>"$log" 2>&1 || { echo "FAILED: $d" >&2; fail=1; }
  done ;;
esac
# Count warning blocks, minus the known Android-only false positive
# (DEVELOP.md: missing_const_for_thread_local on a const thread_local!).
n=$(awk '/^warning/ { if (w != "" && w !~ /missing_const_for_thread_local/) print w; w = $0; next }
         w != "" && /^$/ { if (w !~ /missing_const_for_thread_local/) print w; w = ""; next }
         w != "" { w = w " " $0 }
         END { if (w != "" && w !~ /missing_const_for_thread_local/) print w }' "$log" |
  grep -v 'generated [0-9]* warning' | cut -c1-200 | sort -u | tee /dev/stderr | wc -l)
grep -B2 -A6 '^error' "$log" | head -60 >&2
rm -f "$log"
echo "warnings: $n"
[ "$n" -eq 0 ] && [ $fail -eq 0 ]
