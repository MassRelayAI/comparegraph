#!/usr/bin/env python3
"""Read-only: turn the stored probe snapshots (ui/snapshots/<domHash>.json.gz) of a run into ui-design/1 copies in a NEW folder.
usage: convert.py RUN_DIR PRODUCT OUT_DIR   (RUN_DIR is only read; OUT_DIR must not be inside it)"""
import glob, gzip, json, os, sys

run, product, out = sys.argv[1:4]
assert not os.path.abspath(out).startswith(os.path.abspath(run) + os.sep), "output must be outside the run"
dest = os.path.join(out, "ui", product, "design")
os.makedirs(dest, exist_ok=True)

def px(v):
    return f"{v}px" if isinstance(v, (int, float)) else str(v)

n_out = 0
skipped = []
for f in sorted(glob.glob(os.path.join(run, "ui", product, "**", "*.json"), recursive=True)):
    try:
        cap = json.load(open(f))
    except Exception:
        continue
    if not isinstance(cap, dict) or cap.get("schema") != "ui-evidence/1" and "domHash" not in cap:
        continue
    h = cap.get("domHash")
    snap_path = os.path.join(run, "ui", "snapshots", f"{h}.json.gz")
    if not h or not os.path.exists(snap_path):
        skipped.append(os.path.relpath(f, run) + ": no stored snapshot")
        continue
    snap = json.load(gzip.open(snap_path))
    vp = snap.get("viewport") or {}
    w = vp.get("width") or vp.get("w") or (cap["device"]["width"] if cap.get("device") else None)
    hgt = vp.get("height") or vp.get("h") or (cap["device"]["height"] if cap.get("device") else None)
    if not w or not hgt:
        wh = str(cap.get("viewport", "")).split("x")
        if len(wh) == 2:
            w, hgt = int(wh[0]), int(wh[1])
    els = snap["elements"]
    kept = {}
    nodes = []
    for e in els:
        b = e["box"]
        if b[2] <= 0 or b[3] <= 0:
            continue
        s = e.get("s", {})
        a = e.get("a", {})
        p = e["p"]
        while p >= 0 and p not in kept:
            p = els[p]["p"] if p < len(els) and els[p]["i"] == p else -1
        cl = e.get("cl") or [0, 0, 0, 0]
        node = {"i": len(nodes), "p": kept.get(p, -1), "tag": e["tag"], "box": b}
        if e.get("role"):
            node["role"] = e["role"]
        if e.get("name"):
            node["name"] = e["name"][:40]
        if s.get("pos") and s["pos"] != "static":
            node["pos"] = s["pos"]
        if s.get("oy") in ("auto", "scroll") and len(cl) == 4 and cl[3] > cl[2] + 1:
            node["scroll"] = True
        st = {}
        for k, name in (("c", "color"), ("bg", "background-color"), ("fs", "font-size"), ("fw", "font-weight"), ("ff", "font-family"), ("lh", "line-height"), ("rad", "border-radius"), ("sh", "box-shadow")):
            v = s.get(k)
            if v not in (None, "", "normal", "none", "0px"):
                st[name] = str(v)
        if s.get("pd") and any(s["pd"]):
            st["padding"] = " ".join(px(x) for x in s["pd"])
        if s.get("gap") and any(s["gap"]):
            st["gap"] = " ".join(px(x) for x in s["gap"])
        node["s"] = st
        kept[e["i"]] = node["i"]
        nodes.append(node)
    key_vp = cap.get("viewport")
    doc = {
        "schema": "ui-design/1", "product": product, "screen": cap["screen"], "viewport": key_vp, "width": w, "height": hgt,
        "seat": cap.get("seat", ""), "archetype": cap.get("archetype"),
        "image": {"file": cap["image"]["file"], "sha256": cap["image"].get("sha256", "")} if cap.get("image") else None,
        "completeness": {"nodesTotal": len(els), "nodesKept": len(nodes), "truncated": bool(snap.get("truncated")),
                         "missed": ["converted from the stored probe snapshot: attributes other than role and name, ids and aria-controls were not kept",
                                    "closed shadow roots, cross-origin frames, canvas, hover-only UI"]},
        "nodes": nodes,
    }
    name = f"{cap['screen']}-{key_vp}-{cap.get('seat', 'ref')}.json"
    json.dump(doc, open(os.path.join(dest, name), "w"))
    n_out += 1
print("written", n_out, "skipped", len(skipped))
for s in skipped:
    print(" ", s)
