#!/usr/bin/env python3
"""Runs the Windows build under Wine through many days, sped up: ci/soak/soak.py --seed 1 --days 1
Build for Windows first. Needs what ci/wine-samples.sh needs, gcc, openssl, x11-apps and x11-xserver-utils.

A stand-in for Explorer (desk.c) starts the app and disturbs it. This script plays the
forecast service, which changes the weather every few hours and fails now and then, takes
pictures and judges the numbers. Pictures must cover the old wallpaper, handles, threads and
memory must not grow, and the app must answer, stay up and close. Not covered: real graphics
drivers, a lost graphics device, several monitors, and smooth movement, because without a
graphics card the sped-up app draws less than one frame a second. The events follow from the seed; exactly when each lands
within a frame does not, so repeat a failure with the same seed a few times if need be."""
import argparse, glob, json, os, random, re, shutil, socket, ssl, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
HOUR = 3600
p = argparse.ArgumentParser()
p.add_argument("--seed", type=int, default=random.randrange(10**6))
p.add_argument("--days", type=float, default=1)
p.add_argument("--speed", type=float, default=40, help="much more, and the app takes slow drawing for a hang")
p.add_argument("--out", help="default: /tmp/soak-<seed>")
p.add_argument("--exe", default=f"{ROOT}/target/x86_64-pc-windows-gnu/release/wx-dynamicdesktop.exe")
a = p.parse_args()
a.out = a.out or f"/tmp/soak-{a.seed}"
work = os.path.join(tempfile.gettempdir(), "wxdd-wine")  # shared with wine-samples.sh
if not os.path.exists(f"{work}/d3dcompiler_47.dll"):
    sys.exit("run ci/wine-samples.sh once first: it fetches Microsoft's shader compiler")
shutil.rmtree(a.out, ignore_errors=True)
os.makedirs(a.out)
prefix = f"{a.out}/wine"  # its own, so that several seeds can run at once
print(f"seed {a.seed}, {a.days} days at {a.speed}x, about {a.days * 1440 / a.speed:.0f} minutes, files in {a.out}", flush=True)

def sh(*command, **more):
    return subprocess.run(command, check=True, capture_output=True, text=True, **more).stdout

sh("gcc", "-O2", "-shared", "-fPIC", "-o", f"{a.out}/timeshim.so", f"{HERE}/timeshim.c", "-ldl")
sh("x86_64-w64-mingw32-gcc", "-O2", "-o", f"{a.out}/desk.exe", f"{HERE}/desk.c", "-lgdi32", "-lntdll", "-lcrypt32")
shutil.copy(a.exe, f"{a.out}/app.exe")
shutil.copy(f"{work}/d3dcompiler_47.dll", a.out)

# --- the forecast service; timeshim.c sends the app here ---
os.makedirs(f"{a.out}/ca")
ca, names = f"{a.out}/ca/ca", "DNS:api.open-meteo.com,DNS:air-quality-api.open-meteo.com"
sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "3650", "-subj", "/CN=Soak test CA",
   "-addext", "keyUsage=critical,keyCertSign,cRLSign", "-keyout", ca + ".key", "-out", ca + ".pem")
sh("openssl", "req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=api.open-meteo.com", "-keyout", ca + "-site.key", "-out", ca + ".csr")
with open(ca + ".ext", "w") as f:
    f.write(f"subjectAltName={names}\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n")
sh("openssl", "x509", "-req", "-in", ca + ".csr", "-CA", ca + ".pem", "-CAkey", ca + ".key", "-CAcreateserial", "-days", "3000",
   "-extfile", ca + ".ext", "-out", ca + "-site.pem")
sh("openssl", "x509", "-in", ca + ".pem", "-outform", "der", "-out", ca + ".der")
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(ca + "-site.pem", ca + "-site.key")

wall0 = time.time_ns()  # set again when the app starts
def now():  # the sped up clock, as the app sees it
    passed = time.time_ns() - wall0
    return (wall0 + passed * (a.speed if passed > 0 else 1)) / 1e9

served = {}
CODES = [0, 1, 2, 3, 45, 51, 61, 65, 71, 75, 95, 99]
def forecast(air):
    start = int(now() // 86400) * 86400
    hours = [start + h * HOUR for h in range(168)]
    if air:
        dice = [random.Random(f"{a.seed} air {t // (6 * HOUR)}").random() for t in hours]
        return {"hourly": {"time": hours, "pm10": [200 * d**4 for d in dice], "pm2_5": [120 * d**4 for d in dice], "dust": [300 * d**6 for d in dice]}}
    rows = []
    for t in hours:
        r = random.Random(f"{a.seed} sky {t // (3 * HOUR)}")  # new weather every three hours
        code = r.choice(CODES)
        wet, white = code in (51, 61, 65, 95, 99), code in (71, 75)
        rows.append([code, *(r.randrange(101) for _ in range(4)), wet * r.random() * 8, wet * r.random() * 8, white * r.random() * 4,
                     300 if code == 45 else 20000, r.randrange(30, 100), r.random() * 20, r.randrange(360)])
    keys = "weather_code cloud_cover cloud_cover_low cloud_cover_mid cloud_cover_high rain showers snowfall visibility relative_humidity_2m wind_speed_10m wind_direction_10m".split()
    return {"hourly": {"time": hours, **{k: [row[i] for row in rows] for i, k in enumerate(keys)}}}

dice = random.Random(f"{a.seed} network")
def serve(client):
    try:
        client.settimeout(30)
        how = dice.choices(["fine", "refused", "hangs", "cut off", "garbage", "error 500", "empty"], [14, 1, 1, 1, 1, 1, 1])[0]
        served[how] = served.get(how, 0) + 1
        if how == "refused":
            return
        with tls.wrap_socket(client, server_side=True) as s:
            path = s.recv(8192).split(b" ")[1]
            if how == "hangs":
                time.sleep(40 / a.speed + 1)
                return
            body = json.dumps(forecast(b"air-quality" in path)).encode()
            if how == "garbage":
                body = random.Random(a.seed).randbytes(3000)
            if how == "empty":
                body = b'{"hourly":{"time":[],"weather_code":[]}}'
            status = b"500 Oops" if how == "error 500" else b"200 OK"
            head = b"HTTP/1.1 %s\r\nContent-Length: %d\r\nConnection: close\r\n\r\n" % (status, len(body))
            s.sendall(head + (body[:len(body) // 2] if how == "cut off" else body))
    except (OSError, IndexError) as e:
        print("serve:", how, repr(e), file=sys.stderr)
        pass
    finally:
        client.close()

door = socket.create_server(("127.0.0.1", 0))
def listen():
    while True:
        client, _ = door.accept()
        threading.Thread(target=serve, args=(client,), daemon=True).start()
threading.Thread(target=listen, daemon=True).start()

# --- Wine ---
screen = f":{90 + os.getpid() % 900}"
xvfb = subprocess.Popen(["Xvfb", screen, "-screen", "0", "400x400x24", "-noreset"], stderr=subprocess.DEVNULL)
plain = {"HOME": os.environ["HOME"], "PATH": "/usr/bin:/bin", "DISPLAY": screen, "WINEPREFIX": prefix, "WINEDEBUG": "-all",
         "WINEDLLOVERRIDES": "d3dcompiler_47=n;winemenubuilder.exe=d", "LP_NUM_THREADS": "2"}
# As in desk.c. Small, because there is no graphics card here.
SIZES = [(320, 240), (400, 300), (240, 320)]
wine = "/usr/lib/wine/wine64"
def in_wine(*command):
    subprocess.run([wine, *command], env=plain, check=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
failures, uses, events, shots = [], [], open(f"{a.out}/events.txt", "w"), 0

def memory():
    """The app's own memory in kB, from Linux, because Wine does not say."""
    for status in glob.glob("/proc/[0-9]*/status"):
        try:
            folder = os.path.dirname(status)
            if f"{a.out}/app.exe" in open(folder + "/cmdline").read().replace("\\", "/") and "desk.exe" not in open(folder + "/cmdline").read():
                return int(re.search(r"RssAnon:\s+(\d+)", open(status).read())[1])
        except (OSError, TypeError):
            pass
    return 0

def picture(when):
    global shots
    from PIL import Image
    name = f"{a.out}/{when}.png"
    subprocess.run(f"xwd -root -silent -display {screen} | convert xwd:- {name}", shell=True, check=True)
    image = Image.open(name).convert("RGB")
    w, h = map(int, re.search(r"current (\d+) x (\d+)", sh("xrandr", "-display", screen)).groups())
    image = image.crop((0, 0, w, h))
    image.save(name)
    data = image.resize((32, 32), Image.NEAREST).tobytes()
    pixels = [tuple(data[i:i + 3]) for i in range(0, len(data), 3)]
    bare = sum(q == (255, 0, 255) for q in pixels) / len(pixels)
    shots += 1
    if bare > 0.02:
        failures.append(f"{when}: the old wallpaper shows on {bare:.0%} of the screen")
    elif len(set(pixels)) < 8:
        failures.append(f"{when}: the picture is one flat colour")

try:
    time.sleep(1)
    for w, h in SIZES:
        sh("xrandr", "-display", screen, "--newmode", f"{w}x{h}", "10", *map(str, (w, w + 8, w + 16, w + 24, h, h + 2, h + 4, h + 6)))
        sh("xrandr", "-display", screen, "--addmode", "screen", f"{w}x{h}")
    sh("xrandr", "-display", screen, "--output", "screen", "--mode", "400x300")
    in_wine("cmd", "/c", "exit")
    subprocess.run(["/usr/lib/wine/wineserver64", "-k", "-w"], env=plain)
    # Wine cannot say where the PC is, so a city is picked.
    [local] = glob.glob(f"{prefix}/drive_c/users/*/AppData/Local")
    os.makedirs(f"{local}/WX-DynamicDesktop")
    with open(f"{local}/WX-DynamicDesktop/settings.txt", "w") as f:
        f.write("location = 51.5, -0.13, London\n")
    calm = 25 * 10**9  # normal time while Wine and the app start
    wall0 = time.time_ns() + calm
    fast = {**plain, "LD_PRELOAD": f"{a.out}/timeshim.so", "SOAK_SPEED": str(a.speed), "SOAK_WALL0": str(wall0),
            "SOAK_MONO0": str(time.monotonic_ns() + calm), "SOAK_PORT": str(door.getsockname()[1])}
    desk = subprocess.Popen([wine, f"{a.out}/desk.exe", f"Z:{a.out}/app.exe", str(a.seed), str(a.days), f"Z:{ca}.der"], env=fast,
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    for line in desk.stdout:
        events.write(line)
        events.flush()
        when, what = line.split(" h  ")
        when = f"{float(when):07.3f}"
        if "FAIL" in what:
            failures.append(f"{when}: {what.strip()}")
        if what.startswith("use "):
            use = {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", what)}
            use["private_kb"] = memory()
            uses.append((float(when), use))
        if what.startswith("settled"):
            picture(when)
    if desk.wait():
        failures.append(f"the desktop stand-in ended with {desk.returncode}")
finally:
    subprocess.run(["/usr/lib/wine/wineserver64", "-k", "-w"], env=plain, timeout=20)
    xvfb.kill()

open(f"{a.out}/log.txt", "w").close()
for log in glob.glob(f"{local}/WX-DynamicDesktop/*.*"):
    shutil.copy(log, a.out)
log = open(f"{a.out}/log.txt", errors="replace").read()
if len(uses) < 4:
    print("too short to judge growth")
failures += [line for line in log.splitlines() if "PANIC" in line or "drawing failed" in line]
# Growth: the lowest of the last quarter against the lowest of the second.
if len(uses) >= 4:
    q = len(uses) // 4
    # Mesa alone slowly fills a 32 MB buffer of its own, so memory gets that much room.
    for key, slack in {"handles": 15, "threads": 3, "private_kb": 40000}.items():
        early, late = (min(u[key] for _, u in part) for part in (uses[q:2 * q], uses[-q:]))
        print(f"{key}: {early} early, {late} late, {max(u[key] for _, u in uses)} at most")
        if late > early + slack:
            failures.append(f"{key} grew from {early} to {late}")
print(f"{shots} pictures; forecast answers: {served}")
print("\n".join(f"FAIL {f}" for f in failures) or "PASS")
print(f"repeat with --seed {a.seed} --days {a.days} --speed {a.speed}")
sys.exit(bool(failures))
