"""Remove old signatures and insert compiled classes.dex before alignment/signing."""
import sys
import zipfile

src, dex, dst = sys.argv[1:]
with zipfile.ZipFile(src) as old, zipfile.ZipFile(dst, "w") as new:
    for info in old.infolist():
        name = info.filename.upper()
        if name.startswith("META-INF/") or info.filename == "classes.dex":
            continue
        new.writestr(info, old.read(info.filename))
    new.write(dex, "classes.dex", compress_type=zipfile.ZIP_DEFLATED)
with zipfile.ZipFile(dst) as result:
    assert "classes.dex" in result.namelist()
    assert "AndroidManifest.xml" in result.namelist()
    assert result.testzip() is None
