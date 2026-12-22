from fontTools.ttLib import TTFont
import os, glob
f = TTFont(r"assets\msyh_gb2312.ttf")
cmap = set()
for t in f["cmap"].tables: cmap |= set(t.cmap.keys())
names = []
for p in glob.glob(r"F:\工具\Launcher\Apps\*"):
    names.append(os.path.splitext(os.path.basename(p))[0])
miss = {}
for n in names:
    bad = [c for c in n if ord(c) not in cmap]
    if bad: miss[n] = bad
print("apps", len(names), "missing", len(miss))
for k,v in list(miss.items())[:20]: print(k, v)
