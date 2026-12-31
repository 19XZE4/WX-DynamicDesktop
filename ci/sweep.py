#!/usr/bin/env python3
"""Looks for sudden changes: draws many frames while one key moves, and lists the steps that
stand out from the ones around them. Needs numpy. Everything after -- starts the app:

    ci/sweep.py cloud_low 0 1 200 scene=4 -- wine wx-dynamicdesktop.exe
    ci/sweep.py unix 1798747200 1798833600 1440 lat=33.8 lon=-118.3 cloud_low=0.4 -- wine ...

"jump" is the largest change of a patch of sky from one frame to the next, 0 to 255; "around"
is what the steps near it do. A fade has the same in both. Give drift= so that clouds stay put."""
import os, subprocess, sys, tempfile
import numpy as np

W, H, PATCH = 240, 135, 15
split = sys.argv.index("--")
(key, first, last, steps, *keys), app = sys.argv[1:split], sys.argv[split + 1:]
values = np.linspace(float(first), float(last), int(steps) + 1)

with tempfile.TemporaryDirectory() as folder:
    # Absolute paths of this computer are on drive Z: in Wine.
    drive = "" if os.name == "nt" else "Z:"
    with open(f"{folder}/list", "w") as f:
        for i, v in enumerate(values):
            f.write(f"{drive}{folder}/{i}.bmp width={W} height={H} time=100 {' '.join(keys)} {key}={v:.6f}\n")
    subprocess.run([*app, "--render", f"@{drive}{folder}/list"], stdin=subprocess.DEVNULL, check=True)
    frames = np.array([np.fromfile(f"{folder}/{i}.bmp", np.uint8, offset=54) for i in range(len(values))])

patches = frames.reshape(-1, H // PATCH, PATCH, W // PATCH, PATCH, 4)[..., :3].astype(np.float32).mean((2, 4))
jump = np.abs(np.diff(patches, axis=0)).max((1, 2, 3))
around = np.array([np.median(jump[max(0, i - 4):i + 5]) for i in range(len(jump))])
for i in np.argsort(around - jump)[:10]:
    print(f"{key} {values[i]:.6g} to {values[i + 1]:.6g}: jump {jump[i]:.1f}, around it {around[i]:.1f}")
