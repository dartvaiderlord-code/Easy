"""Add service declaration to cargo-apk generated text manifest."""
import sys
import xml.etree.ElementTree as ET
ns = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", ns)
a = lambda s: "{%s}%s" % (ns, s)
tree = ET.parse(sys.argv[1])
root = tree.getroot()
app = root.find("application")
# Custom Java Activity/Service require the DEX class loader.
assert app is not None
app.set(a("hasCode"), "true")
app.set(a("label"), "Интерком")
app.set(a("icon"), "@drawable/druzhok")
app.set(a("extractNativeLibs"), "true")
for activity in app.findall("activity"):
    if activity.get(a("name")) in ("org.easy.lan.EasyActivity", ".EasyActivity"):
        activity.set(a("theme"), "@android:style/Theme.Material.Light.NoActionBar")
        activity.set(a("windowSoftInputMode"), "adjustResize|stateAlwaysHidden")
        activity.set(a("hardwareAccelerated"), "true")
        activity.set(a("launchMode"), "singleTop")
        activity.set(a("configChanges"), "orientation|keyboardHidden|screenSize|screenLayout|uiMode|keyboard|navigation|density|locale|layoutDirection|fontScale")
for permission in ["FOREGROUND_SERVICE", "FOREGROUND_SERVICE_DATA_SYNC", "POST_NOTIFICATIONS", "WAKE_LOCK", "RECORD_AUDIO"]:
    name = "android.permission." + permission
    if not any(x.get(a("name")) == name for x in root.findall("uses-permission")):
        root.insert(0, ET.Element("uses-permission", {a("name"): name}))
ET.SubElement(app, "service", {a("name"): "org.easy.lan.EasyService", a("exported"): "false", a("foregroundServiceType"): "dataSync"})
ET.SubElement(app, "provider", {a("name"): "org.easy.lan.EasyFileProvider", a("authorities"): "org.easy.lan.attachments", a("exported"): "false", a("grantUriPermissions"): "true"})
tree.write(sys.argv[2], encoding="utf-8", xml_declaration=True)
