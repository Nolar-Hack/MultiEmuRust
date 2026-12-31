#!/bin/bash
# Construit dist/multiemurust.apk. Sans Gradle : les outils du SDK suffisent.
#   ANDROID_HOME, JAVA_HOME : voir README. ABI=x86_64 pour l'émulateur d'Android.
set -euo pipefail
cd "$(dirname "$0")/.."
ABI=${ABI:-arm64-v8a}
case $ABI in arm64-v8a) RUST=aarch64-linux-android ;; x86_64) RUST=x86_64-linux-android ;; *) echo "ABI inconnue" >&2; exit 2 ;; esac
API=28
NDK=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}/toolchains/llvm/prebuilt/linux-x86_64
TOOLS=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
JAR=$ANDROID_HOME/platforms/android-35/android.jar
TARGET=${CARGO_TARGET_DIR:-target}
OUT=$TARGET/apk-$ABI
export PATH=$JAVA_HOME/bin:$PATH
U=${RUST//-/_}
export CC_$U=$NDK/bin/$RUST$API-clang CXX_$U=$NDK/bin/$RUST$API-clang++ AR_$U=$NDK/bin/llvm-ar
export CARGO_TARGET_${U^^}_LINKER=$NDK/bin/$RUST$API-clang
# Tout le code est optimisé d'un bloc, en soignant ce qui sert le plus en jeu : `usage.profdata`
# l'a mesuré (voir README). Sans ce fichier, ou s'il a vieilli, la construction marche quand même.
export CARGO_PROFILE_RELEASE_LTO=${LTO:-fat} CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4
[ -f android/usage.profdata ] && export CARGO_TARGET_${U^^}_RUSTFLAGS="-Cprofile-use=$PWD/android/usage.profdata"
export MER_BUILD=${MER_BUILD:-$(bash android/version.sh)}
cargo build --release --target "$RUST" -p multiemurust-android

rm -rf "$OUT"; mkdir -p "$OUT/lib/$ABI" "$OUT/assets" "$OUT/classes" "$OUT/gen"
"$NDK/bin/llvm-strip" -o "$OUT/lib/$ABI/libmultiemurust.so" "$TARGET/$RUST/release/libmultiemurust.so"
"$NDK/bin/llvm-strip" -o "$OUT/lib/$ABI/libc++_shared.so" "$NDK/sysroot/usr/lib/$RUST/libc++_shared.so"
# Le pilote Turnip, s'il a été déposé là (voir THIRD-PARTY.md), et de quoi le charger depuis une application.
if [ "$ABI" = arm64-v8a ] && [ -f dist/turnip/libvulkan_freedreno.so ]; then
    cp dist/turnip/libvulkan_freedreno.so "$OUT/lib/$ABI/"
    cp dist/turnip/LICENSE "$OUT/assets/turnip-licence.txt"
    for n in hardware sync; do "$NDK/bin/$RUST$API-clang" -shared -O2 -Wl,-soname,lib$n.so -Wl,-z,max-page-size=16384 -o "$OUT/lib/$ABI/lib$n.so" android/turnip/$n.c; done
fi
if [ -d dist/shaders ]; then
    python3 - dist/shaders "$OUT/assets/shaders.zip" <<'PY'
import os, sys, zipfile
src, out = sys.argv[1:]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for d, _, files in os.walk(src):
        for f in sorted(files):
            p = os.path.join(d, f)
            z.write(p, os.path.relpath(p, src))
PY
fi
# Le numéro suit la date du code (`version.sh`) : Android garde toujours la version la plus récente, même quand une autre est livrée avec le système.
"$TOOLS/aapt2" compile --dir android/res -o "$OUT/res.zip"
"$TOOLS/aapt2" link -I "$JAR" --manifest android/AndroidManifest.xml --replace-version --version-code "$MER_BUILD" -A "$OUT/assets" -0 zip -o "$OUT/base.apk" "$OUT/res.zip"
find android/java -name '*.java' > "$OUT/sources"
javac -nowarn --release 17 -classpath "$JAR" -d "$OUT/classes" @"$OUT/sources"
"$TOOLS/d8" --release --min-api $API --lib "$JAR" --output "$OUT" $(find "$OUT/classes" -name '*.class')
(cd "$OUT" && python3 - <<'PY'
import os, zipfile
with zipfile.ZipFile("base.apk", "a") as z:
    z.write("classes.dex", compress_type=zipfile.ZIP_DEFLATED)
    # Non compressées : Android les charge directement depuis l'APK.
    for d, _, files in os.walk("lib"):
        for f in files:
            z.write(os.path.join(d, f), compress_type=zipfile.ZIP_STORED)
PY
)
"$TOOLS/zipalign" -f -P 16 4 "$OUT/base.apk" "$OUT/aligned.apk"
# Clé de développement, gardée hors du projet : la même est nécessaire pour mettre à jour l'application.
KEY=${MULTIEMURUST_KEY:-$HOME/android/debug.keystore}
[ -f "$KEY" ] || keytool -genkeypair -keystore "$KEY" -storepass android -alias debug -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=MultiEmuRust debug"
mkdir -p dist
"$TOOLS/apksigner" sign --ks "$KEY" --ks-pass pass:android --out dist/multiemurust.apk "$OUT/aligned.apk"
rm -f dist/multiemurust.apk.idsig
ls -la dist/multiemurust.apk
