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
# The sole native composer must exist before keyboard focus.
import xml.etree.ElementTree as ET
def tap_node(description=None,clazz=None):
    for _ in range(12):
        adb("shell","uiautomator","dump","/sdcard/easy-ui.xml")
        root=ET.fromstring(adb("shell","cat","/sdcard/easy-ui.xml"))
        for node in root.iter("node"):
            if (description and node.get("content-desc")==description) or (clazz and node.get("class")==clazz):
                x1,y1,x2,y2=map(int,re.findall(r"\d+",node.get("bounds","")))
                tap((x1+x2)//2,(y1+y2)//2);return
        time.sleep(1)
    # Android can omit a non-focusable popup from accessibility dumps.
    # Fall back to its actual measured screen coordinates and still verify behavior.
    if description=="Прикрепить файл" or clazz=="android.widget.EditText":
        x,y,w,h=map(int,wait_log(r"Composer bounds=(\d+),(\d+),(\d+),(\d+)","EasyComposer"))
        if w>0 and h>0:
            tap(x+h//2 if description else x+w//2,y+h//2)
            return
    raise RuntimeError("Missing native widget "+str(description or clazz))
wait_log(r"(Native editor opened)","EasyComposer")
tap_node(description="Прикрепить файл")
wait_log(r"(Document picker requested)","EasyComposer")
time.sleep(2)
adb("shell","input","keyevent","4")
time.sleep(2)
tap_node(clazz="android.widget.EditText")
wait_log(r"(Native editor focused=true)","EasyComposer")
wait_log(r"(IME=1 composerY=\d+)","EasyComposer")
# Validate the actual Rust chat viewport is within the screen and above the editor.
time.sleep(1)
right,width,bottom,composer=map(int,wait_log(r"Chat bounds right=(\d+) width=(\d+) bottom=(\d+) composer=(\d+) ime=1","EasyRust"))
assert right<=width+2, (right,width)
assert -3<=composer-bottom<=50, (bottom,composer)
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
