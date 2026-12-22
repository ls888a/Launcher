from fontTools.ttLib import TTCollection
from fontTools.subset import Subsetter, Options
import sys
coll = TTCollection(r"C:\Windows\Fonts\msyh.ttc")
print("faces", len(coll.fonts))
f = coll.fonts[0]
name = f["name"].getDebugName(4); print("face0", name)
f.save(r"assets\_face0.ttf")

def sub(chars, out):
    font = TTCollection(r"C:\Windows\Fonts\msyh.ttc").fonts[0]
    opts = Options()
    opts.layout_features = ["*"]
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    opts.recalc_bounds = True
    opts.drop_tables += ["DSIG"]
    s = Subsetter(options=opts)
    s.populate(unicodes=[ord(c) for c in chars])
    s.subset(font)
    font.save(out)
    import os; print(out, round(os.path.getsize(out)/1048576,2), "MB", len(chars), "chars")

# GB2312 全集 + 拉丁/标点/常用符号
g=[]
for lo in range(0xA1,0xFE+1):
    for hi in range(0xA1,0xFE+1):
        try: g.append(bytes([lo,hi]).decode("gb2312"))
        except Exception: pass
base = [chr(c) for c in range(0x20,0x7F)] + [chr(c) for c in range(0xA0,0x100)]
more = [chr(c) for c in range(0x2000,0x2070)] + [chr(c) for c in range(0x2190,0x22FF)] + [chr(c) for c in range(0x25A0,0x26FF)] + [chr(c) for c in range(0x3000,0x3040)] + [chr(c) for c in range(0xFF00,0xFFF0)] + list("●○◎◐◑▲△▼▽■□◆◇★☆…—·")
chars = list(dict.fromkeys(base + g + more))
sub(chars, r"assets\msyh_gb2312.ttf")
