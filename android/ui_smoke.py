"""Exercise native Android list, input, selection and picker through accessibility."""
import re, subprocess, time, xml.etree.ElementTree as ET
def adb(*args):return subprocess.check_output(["adb",*args],text=True,timeout=30)
def nodes():
    adb("shell","uiautomator","dump","/sdcard/easy-ui.xml")
    return list(ET.fromstring(adb("shell","cat","/sdcard/easy-ui.xml")).iter("node"))
def bounds(n):return tuple(map(int,re.findall(r"\d+",n.get("bounds",""))))
def find(test,tries=15):
    for _ in range(tries):
        for n in nodes():
            if test(n):return n
        time.sleep(1)
    raise RuntimeError("Missing native widget; last visible nodes: "+str([(n.get("text"),n.get("content-desc"),n.get("class")) for n in nodes()]))
def tap(n):
    x,y,X,Y=bounds(n);adb("shell","input","tap",str((x+X)//2),str((y+Y)//2))
tap(find(lambda n:n.get("content-desc")=="Чат Easy CI" or n.get("text")=="Easy CI"))
find(lambda n:n.get("class")=="android.widget.EditText")
msg=find(lambda n:n.get("text")=="Smoke test" and n.get("class")=="android.widget.TextView")
assert msg.get("class")=="android.widget.TextView",msg.attrib
tap(msg)
find(lambda n:n.get("content-desc")=="Копировать выбранное")
tap(find(lambda n:n.get("text","").startswith("A longer message") and n.get("class")=="android.widget.TextView"))
find(lambda n:n.get("content-desc")=="Выбрано 2")
# Messages in this fixture are incoming; tap the blank right side of the list.
list_node=find(lambda n:n.get("class")=="android.widget.ListView")
a,b,A,B=bounds(list_node)
adb("shell","input","tap",str(A-8),str((b+B)//2))
find(lambda n:n.get("content-desc")=="Файлы чата")
# Tap the device avatar and choose a tablet override.
tap(find(lambda n:n.get("content-desc")=="Изменить иконку Easy CI"))
tap(find(lambda n:n.get("text")=="Планшет"))
find(lambda n:n.get("content-desc")=="Изменить иконку Easy CI")
x,y,X,Y=bounds(msg)
assert X-x>=45 and Y-y>=15, msg.attrib
long=find(lambda n:n.get("text","").startswith("A longer message") and n.get("class")=="android.widget.TextView")
lx,ly,lX,lY=bounds(long)
assert lX-lx>X-x and lY-ly>Y-y,(msg.attrib,long.attrib)
editor=find(lambda n:n.get("class")=="android.widget.EditText")
tap(editor)
adb("shell","input","text","EasyCI")
time.sleep(2)
editor=find(lambda n:n.get("class")=="android.widget.EditText" and "EasyCI" in n.get("text",""))
chat=find(lambda n:n.get("class")=="android.widget.ListView")
assert bounds(chat)[3]<=bounds(editor)[1]+12,(bounds(chat),bounds(editor))
assert bounds(editor)[1]-bounds(chat)[3]<120,(bounds(chat),bounds(editor))
with open("android-keyboard.png","wb") as out:subprocess.run(["adb","exec-out","screencap","-p"],stdout=out,check=True)
tap(find(lambda n:n.get("content-desc")=="Прикрепить файл"))
for _ in range(20):
    if re.search(r"mCurrentFocus.*documentsui",adb("shell","dumpsys","window"),re.I):break
    time.sleep(1)
else:raise RuntimeError("System document picker did not become active")
with open("android-picker.png","wb") as out:subprocess.run(["adb","exec-out","screencap","-p"],stdout=out,check=True)
adb("shell","input","keyevent","4")
find(lambda n:n.get("class")=="android.widget.EditText" and "EasyCI" in n.get("text",""))

tap(find(lambda n:n.get("content-desc")=="Файлы чата"))
find(lambda n:n.get("content-desc")=="Список" or n.get("content-desc")=="Плитка")
tap(find(lambda n:n.get("content-desc")=="Список" or n.get("content-desc")=="Плитка"))
find(lambda n:n.get("text")=="+  Добавить файлы")

tap(find(lambda n:n.get("content-desc")=="Открыть чат"))
find(lambda n:n.get("class")=="android.widget.EditText")
tap(find(lambda n:n.get("content-desc")=="Назад"))
tap(find(lambda n:n.get("content-desc")=="Файлы Easy CI"))
find(lambda n:n.get("text")=="+  Добавить файлы")
