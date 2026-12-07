#!/usr/bin/env bash
set -euo pipefail
trap 'adb logcat -d -v threadtime > android-startup.log || true' EXIT
adb install -r -g "$1"
# Notification permission must not cover the chat in the interaction test.
adb shell pm grant org.easy.lan android.permission.POST_NOTIFICATIONS
adb shell settings put secure show_ime_with_hard_keyboard 1
adb logcat -c
adb shell am force-stop org.easy.lan
adb shell am start -W -n org.easy.lan/.EasyActivity
for i in $(seq 1 30); do
    if adb logcat -d -s EasyRust:I | grep -q 'Easy network listener ready'; then break; fi
    sleep 1
done
sleep 5
adb logcat -d -v threadtime > android-startup.log
grep -F 'Easy UI initialized' android-startup.log
grep -F 'Easy network listener ready' android-startup.log
adb shell pidof org.easy.lan
if grep -E 'Unable to instantiate activity.*org.easy.lan|Rust panic:|eframe startup error:' android-startup.log; then exit 1; fi
adb shell dumpsys activity activities > android-activities.log
# Some Android 14 builds report the focused activity under a different label.
# Verify the app process, Rust UI marker, and a real activity record.
grep -E 'ActivityRecord.*org.easy.lan/.EasyActivity' android-activities.log
adb exec-out screencap -p > android-startup.png

# Test the real Rust chat UI and native input channel with a local synthetic peer.
adb forward tcp:45872 tcp:45871
python3 - <<'PY'
import socket,struct,json,uuid
who={"id":str(uuid.uuid4()),"name":"Easy CI"}
for text in ["Smoke test","A longer message must wrap inside its bubble without losing any of the words."]:
    packet=json.dumps({"magic":"easy-lan-v1","who":who,"body":{"Text":text}}).encode()
    with socket.create_connection(("127.0.0.1",45872),timeout=10) as s:
        s.sendall(struct.pack(">I",len(packet))+packet)
        reply=s.recv(1)
        assert reply==b"\x01",f"Message {text!r} was not acknowledged: {reply!r}"
PY
sleep 3
python3 android/ui_smoke.py
adb forward --remove tcp:45872
