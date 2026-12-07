#!/usr/bin/env bash
set -euo pipefail
trap 'adb logcat -d -v threadtime > android-startup.log || true' EXIT
adb install -r "$1"
adb logcat -c
adb shell am start -W -n org.easy.lan/.EasyActivity
for i in $(seq 1 30); do
    if adb logcat -d -s EasyRust:I | grep -q 'Easy UI initialized'; then break; fi
    sleep 1
done
sleep 5
adb logcat -d -v threadtime > android-startup.log
grep -F 'Easy UI initialized' android-startup.log
adb shell pidof org.easy.lan
if grep -E 'Unable to instantiate activity.*org.easy.lan|Rust panic:|eframe startup error:' android-startup.log; then exit 1; fi
adb shell dumpsys activity activities > android-activities.log
# Some Android 14 builds report the focused activity under a different label.
# Verify the app process, Rust UI marker, and a real activity record.
grep -E 'ActivityRecord.*org.easy.lan/.EasyActivity' android-activities.log
adb exec-out screencap -p > android-startup.png
