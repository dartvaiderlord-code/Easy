"""Basic emulator interaction smoke test, no production test hooks."""
import re
import subprocess
import time

def adb(*args):
    return subprocess.check_output(["adb",*args],text=True,timeout=30)

def wait_log(pattern,tag,seconds=25):
    for _ in range(seconds):
        log=adb("logcat","-d","-s",tag+":I")
        matches=re.findall(pattern,log)
        if matches:return matches[-1]
        time.sleep(1)
    raise RuntimeError("Missing "+pattern)

def tap(x,y):
    adb("shell","input","tap",str(int(x)),str(int(y)))

# The native screen on the emulator starts at (0,0) in edge-to-edge mode.
# Use the actual egui widget layout rather than hard-coded display dimensions.
x,y=wait_log(r"Device row at (\d+),(\d+)","EasyRust")
tap(x,y)
time.sleep(2)
# Attachment button must work before focusing the keyboard.
px,py=wait_log(r"Composer plus at (\d+),(\d+)","EasyRust")
tap(px,py)
wait_log(r"(Document picker requested)","EasyComposer")
time.sleep(2)
adb("shell","input","keyevent","4")
time.sleep(2)
x,y,w,h=map(int,wait_log(r"layout=(-?\d+),(-?\d+),(\d+),(\d+)","EasyComposer"))
tap(x+w//2,y+h//2)
wait_log(r"(Native editor focused=true)","EasyComposer")
adb("shell","input","text","EasyCI")
time.sleep(1)
with open("android-keyboard.png","wb") as out:
    subprocess.run(["adb","exec-out","screencap","-p"],stdout=out,check=True,timeout=15)
# The native editor plus button is accessible through Android UIAutomator.
import xml.etree.ElementTree as ET
adb("shell","uiautomator","dump","/sdcard/easy-ui.xml")
xml=adb("shell","cat","/sdcard/easy-ui.xml")
root=ET.fromstring(xml)
for node in root.iter("node"):
    if node.get("content-desc")=="Прикрепить файл":
        x1,y1,x2,y2=map(int,re.findall(r"\d+",node.get("bounds","")))
        tap((x1+x2)//2,(y1+y2)//2)
        break
else:
    raise RuntimeError("Native attachment button not accessible")
for _ in range(25):
    if adb("logcat","-d","-s","EasyComposer:I").count("Document picker requested")>=2:break
    time.sleep(1)
else:raise RuntimeError("Second picker request missing")
for _ in range(15):
    activities=adb("shell","dumpsys","activity","activities")
    if re.search(r"(?:mResumedActivity|topResumedActivity).*documentsui",activities,re.I) or re.search(r"mCurrentFocus.*documentsui",adb("shell","dumpsys","window"),re.I):break
    time.sleep(1)
else:
    raise RuntimeError("System document picker did not become active")
with open("android-picker.png","wb") as out:
    subprocess.run(["adb","exec-out","screencap","-p"],stdout=out,check=True,timeout=15)
adb("shell","input","keyevent","4")
