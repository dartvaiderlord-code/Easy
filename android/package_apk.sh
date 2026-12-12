#!/usr/bin/env bash
set -euo pipefail
APK_DIR="${1:?APK directory required}"
TOOLS="$ANDROID_HOME/build-tools/34.0.0"
PLATFORM="$ANDROID_HOME/platforms/android-34/android.jar"
mkdir -p "$RUNNER_TEMP/easy-java/classes" "$RUNNER_TEMP/easy-java/dex"
javac -source 8 -target 8 -classpath "$PLATFORM" -d "$RUNNER_TEMP/easy-java/classes" android/*.java
jar cf "$RUNNER_TEMP/easy-java/bridge.jar" -C "$RUNNER_TEMP/easy-java/classes" .
"$TOOLS/d8" --min-api 23 --lib "$PLATFORM" --output "$RUNNER_TEMP/easy-java/dex" "$RUNNER_TEMP/easy-java/bridge.jar"
python3 android/patch_manifest.py ${APK_DIR}/AndroidManifest.xml "$RUNNER_TEMP/AndroidManifest.xml"
mkdir -p "$RUNNER_TEMP/easy-java/res/drawable-nodpi"
cp assets/druzhok.png "$RUNNER_TEMP/easy-java/res/drawable-nodpi/druzhok.png"
"$TOOLS/aapt" package -f -M "$RUNNER_TEMP/AndroidManifest.xml" -S "$RUNNER_TEMP/easy-java/res" -I "$PLATFORM" -F "$RUNNER_TEMP/easy-manifest.apk"
python3 android/add_dex.py ${APK_DIR}/Intercom.apk "$RUNNER_TEMP/easy-java/dex/classes.dex" "$RUNNER_TEMP/easy-unsigned.apk" "$RUNNER_TEMP/easy-manifest.apk"
"$TOOLS/zipalign" -p -f 4 "$RUNNER_TEMP/easy-unsigned.apk" "$RUNNER_TEMP/easy-aligned.apk"
"$TOOLS/apksigner" sign --ks "$CARGO_APK_RELEASE_KEYSTORE" --ks-pass env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD --out ${APK_DIR}/Intercom.apk "$RUNNER_TEMP/easy-aligned.apk"
