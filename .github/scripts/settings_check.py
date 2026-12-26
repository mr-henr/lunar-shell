"""Works every option of Lunar's settings window with the real mouse, on a
real Windows desktop, and checks what each one does.

For every option: it is found in its section, each of its values is clicked,
the value must reach config.toml, and its effect must show: on the screen
(two captures must differ), in the windows, in the registry or in Lunar's
log. The result is a table in results.md and results.json, with the captures
beside them.

    python settings_check.py --exe lunar-ui.exe --out out [--only dock.scale]
"""

import argparse
import contextlib
import ctypes
import hashlib
import json
import os
import re
import subprocess
import sys
import threading
import time
import tomllib
import traceback
import uuid
import winreg
from ctypes import wintypes
from pathlib import Path

import tomli_w
from PIL import Image, ImageChops, ImageDraw, ImageGrab

u32 = ctypes.WinDLL("user32", use_last_error=True)
u32.SetProcessDPIAware()
LOGS = Path(os.environ["LOCALAPPDATA"]) / "Lunar" / "logs"
CONFIG = Path(os.environ["APPDATA"]) / "Lunar" / "config.toml"
WIDGETS = CONFIG.with_name("widgets.toml")
CLIPBOARD = LOGS.parent / "clipboard.toml"
MAP = LOGS / "settings-map.txt"
COMMAND = LOGS / "check-command.txt"

SIDE, SECTION_TOP, SECTION_H = 216, 102, 38
VK = dict(win=0x5B, ctrl=0x11, tab=0x09, enter=0x0D, esc=0x1B, space=0x20, delete=0x2E, r=0x52, v=0x56, w=0x57, x=0x58)
VK |= dict(left=0x25, up=0x26, right=0x27, down=0x28)

OUT = Path("out")
PROC = None
LAYOUT = {}  # key -> section index
RESULTS = {}


class Failed(Exception):
    pass


def expect(ok, why):
    if not ok:
        raise Failed(why)


def wait(check, seconds=6.0, every=0.15):
    end = time.time() + seconds
    while True:
        value = check()
        if value or time.time() > end:
            return value
        time.sleep(every)


# ----------------------------------------------------------------- windows


def window(cls):
    return u32.FindWindowW(cls, None)


def visible(cls):
    h = window(cls)
    return bool(h and u32.IsWindowVisible(h))


def bounds(h):
    r = wintypes.RECT()
    u32.GetWindowRect(h, ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


def panel(h):
    """What is seen of a window: its shape, without the room it slides in."""
    l, t, r, b = bounds(h)
    shape = wintypes.RECT()
    if u32.GetWindowRgnBox(h, ctypes.byref(shape)) > 1:
        return l + shape.left, t + shape.top, l + shape.right, t + shape.bottom
    return l, t, r, b


def lunar(name):
    return "LunarShell." + name


def work_area():
    r = wintypes.RECT()
    u32.SystemParametersInfoW(0x30, 0, ctypes.byref(r), 0)
    return r.left, r.top, r.right, r.bottom


def screen_size():
    return u32.GetSystemMetrics(0), u32.GetSystemMetrics(1)


def move(x, y):
    u32.SetCursorPos(int(x), int(y))
    # A real move, so windows see it.
    u32.mouse_event(0x0001, 1, 0, 0, 0)
    u32.mouse_event(0x0001, -1 & 0xFFFFFFFF, 0, 0, 0)


def button(down):
    u32.mouse_event(0x0002 if down else 0x0004, 0, 0, 0, 0)


def click(x, y):
    move(x, y)
    time.sleep(0.12)
    button(True)
    time.sleep(0.05)
    button(False)
    time.sleep(0.15)


def key(*names):
    codes = [VK.get(n) or ord(n.upper()) for n in names]
    for c in codes:
        u32.keybd_event(c, 0, 0, 0)
        time.sleep(0.04)
    for c in reversed(codes):
        u32.keybd_event(c, 0, 2, 0)
        time.sleep(0.04)


def wheel(notches):
    u32.mouse_event(0x0800, 0, 0, ctypes.c_ulong(int(notches * 120)).value, 0)


def park():
    """The mouse where nothing reacts to it."""
    w, h = screen_size()
    move(6, h // 2)


# ---------------------------------------------------------------- captures


def grab(box=None):
    return ImageGrab.grab(bbox=box, all_screens=False).convert("RGB")


def changed(a, b, by=14):
    """Share of the pixels that differ clearly: by more than `by` of 255."""
    if a.size != b.size:
        return 1.0
    diff = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > by else 0)
    return diff.histogram()[255] / (a.size[0] * a.size[1])


def bar():
    w, _ = screen_size()
    return grab((0, 0, w, 60))


def dock_box():
    w, h = screen_size()
    return (0, h - 190, w, h)


def dock():
    return grab(dock_box())


def beside():
    """The desktop left of the settings window, where only the wallpaper
    shows."""
    w, h = screen_size()
    return grab((20, 120, 420, h - 220))


# ------------------------------------------------------------------- Lunar


def command(text, seconds=2.5):
    COMMAND.write_text(text)
    wait(lambda: not COMMAND.exists(), 4)
    time.sleep(seconds)


def log_text(name="ui.log"):
    p = LOGS / name
    return p.read_text("utf-8", "replace") if p.exists() else ""


class LogMark:
    def __init__(self, name="ui.log"):
        self.name, self.start = name, len(log_text(name))

    def new(self):
        return log_text(self.name)[self.start :]

    def saw(self, pattern, seconds=8):
        return bool(wait(lambda: re.search(pattern, self.new()), seconds, 0.4))


def config():
    for _ in range(10):
        try:
            return tomllib.loads(CONFIG.read_text("utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            time.sleep(0.1)
    raise Failed("config.toml could not be read")


def value_of(cfg, name):
    for part in name.split("."):
        if part not in cfg:
            return None
        cfg = cfg[part]
    return cfg


BASE = {"shell.language": "pt-BR"}


def prepare(**more):
    """Starts from the defaults with `more` set, written as if by hand."""
    dismiss_dialogs()
    cfg = {}
    for name, value in (BASE | {k.replace("__", "."): v for k, v in more.items()}).items():
        section, last = name.split(".")
        cfg.setdefault(section, {})[last] = value
    text = tomli_w.dumps(cfg)
    if CONFIG.exists() and CONFIG.read_text("utf-8") == text:
        return
    mark = LogMark()
    CONFIG.write_text(text, "utf-8")
    expect(mark.saw("settings reloaded", 8), "the settings file was not read again")
    time.sleep(1.2)


def no_location_prompt():
    """Windows asks about the location in a dialog over everything."""
    path = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location"
    for root in (winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE):
        for sub in (path, path + r"\NonPackaged"):
            try:
                with winreg.CreateKey(root, sub) as k:
                    winreg.SetValueEx(k, "Value", 0, winreg.REG_SZ, "Deny")
            except OSError as e:
                print(f"location stays as it is: {e}")


def start_app(exe):
    global PROC
    # Windows Server comes with transparency off.
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize") as k:
        winreg.SetValueEx(k, "EnableTransparency", 0, winreg.REG_DWORD, 1)
    # And with animations off, which also keeps the wallpaper still.
    u32.SystemParametersInfoW(0x1043, 0, ctypes.c_void_p(1), 3)
    PROC = subprocess.Popen([str(exe), "--check", "7000"])
    expect(wait(lambda: visible(lunar("Dock")), 20), "the dock did not show")
    time.sleep(3)


def settings_open():
    # A window on its way out still counts as visible until it has faded.
    time.sleep(0.4)
    if not visible(lunar("Settings")):
        command("settings", 1.0)
        expect(wait(lambda: visible(lunar("Settings")), 5), "Settings did not open")
    u32.SetForegroundWindow(window(lunar("Settings")))


def read_map():
    """(section, view top, view height, scroll), controls."""
    for _ in range(10):
        try:
            lines = MAP.read_text("utf-8").splitlines()
            head = lines[0].split("\t")
            hits = [l.split("\t") for l in lines[1:]]
            hits = [(h[0], h[1], h[2], tuple(float(v) for v in h[3:7])) for h in hits]
            return (int(head[1]), float(head[3]), float(head[4]), float(head[5])), hits
        except (OSError, IndexError, ValueError):
            time.sleep(0.1)
    raise Failed("the settings window did not report its controls")


def scale():
    return u32.GetDpiForWindow(window(lunar("Settings"))) / 96


def open_section(i):
    settings_open()
    if read_map()[0][0] != i:
        s = scale()
        x, y, *_ = bounds(window(lunar("Settings")))
        click(x + (SIDE / 2) * s, y + (SECTION_TOP + i * SECTION_H + 17) * s)
        expect(wait(lambda: read_map()[0][0] == i, 4), f"section {i} did not open")


def find(name, action, option=None):
    """Where a control is on screen, after scrolling to it."""
    open_section(LAYOUT[name])
    for _ in range(40):
        (_, top, height, _), hits = read_map()
        found = [h[3] for h in hits if h[0] == name and h[1] == action and (option is None or h[2] == option)]
        if not found:
            return None
        x, y, w, h = found[-1]
        if y >= top and y + h <= top + height:
            time.sleep(0.25)
            return x, y, w, h
        s = scale()
        wx, *_ = bounds(window(lunar("Settings")))
        move(wx + (SIDE + 30) * s, top + height / 2)
        before = read_map()[0][3]
        wheel(1 if y < top else -1)
        wait(lambda: read_map()[0][3] != before, 1)
    raise Failed(f"{name} could not be scrolled into view")


def press(name, action, option=None, at=0.5):
    box = find(name, action, option)
    expect(box, f"the control {action} {option or ''} is not on the page")
    x, y, w, h = box
    if action == "toggle":
        at = 0.97
    click(x + w * at, y + h / 2)


def same(a, b):
    return abs(a - b) < 1e-6 if isinstance(a, float) and isinstance(b, (int, float)) else a == b


def choose(name, value):
    """Sets an option with the mouse and waits for config.toml."""
    now = value_of(config(), name)
    if isinstance(value, bool):
        if now is None or now != value:
            press(name, "toggle")
            # The file had no value yet and the default was the wanted one.
            if now is None and wait(lambda: value_of(config(), name) is not None, 3) is not None:
                if value_of(config(), name) != value:
                    press(name, "toggle")
    else:
        press(name, "choice", value)
        if now is None:
            now = value
    ok = wait(lambda: same(value_of(config(), name), value), 3)
    expect(ok or (value_of(config(), name) is None), f"{value} did not reach config.toml")
    time.sleep(0.9)


def restore(name):
    """The arrow beside the label puts the default back."""
    if find(name, "reset") is None:
        return
    before = value_of(config(), name)
    press(name, "reset")
    expect(wait(lambda: value_of(config(), name) != before, 3), "the default did not come back")
    expect(wait(lambda: find(name, "reset") is None, 3), "the arrow stayed after going back to the default")


SHOTS = {}


def look(name, label, picture):
    SHOTS.setdefault(name, []).append((label, picture))
    return picture


def differ(name, values, see, least=0.0004, change=None, by=14):
    """Each value must look different from the one before."""
    change = change or (lambda v: choose(name, v))
    seen = []
    for v in values:
        change(v)
        park()
        time.sleep(0.8)
        seen.append(look(name, str(v), see()))
    # What moves by itself (a clock) is not the option's doing.
    noise = changed(see(), see(), by)
    shares = [changed(a, b, by) for a, b in zip(seen, seen[1:])]
    for v, share in zip(values[1:], shares):
        expect(share > max(least, noise * 2), f"nothing changed on screen with {v} ({share:.4%})")
    return f"{len(values)} valores, cada um com imagem diferente"


# ------------------------------------------------------------ test helpers


def notepad(title="lunar-check", maximized=False):
    f = OUT / f"{title}.txt"
    f.write_text("Lunar\n")
    p = subprocess.Popen(["notepad.exe", str(f.resolve())])

    def handle():
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(h, _):
            buf = ctypes.create_unicode_buffer(300)
            u32.GetWindowTextW(h, buf, 300)
            if title in buf.value and u32.IsWindowVisible(h):
                found.append(h)
            return True

        u32.EnumWindows(each, 0)
        return found[0] if found else None

    h = wait(handle, 10)
    expect(h, "Notepad did not open")
    if maximized:
        u32.ShowWindow(h, 3)
        time.sleep(1)
    return p, h


def close(p, h=None):
    if h:
        u32.PostMessageW(h, 0x0010, 0, 0)
        time.sleep(0.6)
    p.kill()
    subprocess.run(["taskkill", "/f", "/im", "notepad.exe"], capture_output=True)


def tray_app(changing=False):
    """A program with an icon in the tray (that changes now and then)."""
    script = r"""
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$n = New-Object System.Windows.Forms.NotifyIcon
$n.Icon = [System.Drawing.SystemIcons]::Warning; $n.Text = 'Lunar check'; $n.Visible = $true
$t = New-Object System.Windows.Forms.Timer; $t.Interval = 7000
$t.add_Tick({ if ($n.Icon -eq [System.Drawing.SystemIcons]::Warning) { $n.Icon = [System.Drawing.SystemIcons]::Error } else { $n.Icon = [System.Drawing.SystemIcons]::Warning } })
if (%s) { $t.Start() }
[System.Windows.Forms.Application]::Run()
""" % ("$true" if changing else "$false")
    p = subprocess.Popen(["powershell", "-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
    time.sleep(6)
    return p


def dock_icon(name="lunar-check"):
    """Moves over the dock until the icon of a running app shows its name or
    previews; the middle of the dock otherwise."""
    w, h = screen_size()
    return w // 2, h - 40


CHECKS = {}


def check(name, **prep):
    def wrap(f):
        CHECKS[name] = (f, prep)
        return f

    return wrap


def visual(name, values, see, least=0.0004, by=14, **prep):
    CHECKS[name] = (lambda: differ(name, values, see, least, by=by), prep)


# How little two dark glass colors differ, of 255.
DARK = 1


def needs_pc(name, why, values=()):
    def run():
        for v in values:
            choose(name, v)
        raise NotHere(why)

    CHECKS[name] = (run, {})


def battery_here():
    """Whether this machine has a battery, as Lunar reads it."""
    ask = "(Get-CimInstance Win32_Battery | Measure-Object).Count"
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True).stdout
    print("batteries:", out.strip(), flush=True)
    return out.strip() not in ("", "0")


def needs_battery(name, why, values=()):
    """Without a battery the option shows turned off, with the reason, and
    can only be turned off."""

    def run():
        if battery_here():
            for v in values:
                choose(name, v)
            raise NotHere(why)
        if find(name, "toggle") is not None:
            choose(name, False)
        expect(find(name, "toggle") is None, "without a battery the option still takes clicks")
        raise NotHere(why + "; sem bateria aparece desativada")

    CHECKS[name] = (run, {})


class NotHere(Exception):
    """Works in the window and the file; the effect needs other hardware."""


# --------------------------------------------------------------- the checks

# Appearance
def whole():
    """Bar, dock and the settings window together."""
    return grab()


visual("theme.look", ["luar", "eclipse", "classic"], whole, 0.005)
visual("theme.accent", ["wallpaper", "#4C8DFF", "#8E6CFF", "#2BB673", "#FF8A3D", "#FF4F7B", "auto"], whole, 0.0005)
visual("theme.tint", ["graphite", "midnight", "plum", "forest", "espresso", "default"], whole, 0.05, DARK)


def glass_here():
    """Whether Windows draws translucent surfaces on this machine."""
    ask = "[Windows.UI.ViewManagement.UISettings,Windows.UI.ViewManagement,ContentType=WindowsRuntime]::new().AdvancedEffectsEnabled"
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True).stdout
    print("translucent surfaces:", out.strip(), flush=True)
    return "True" in out


def translucent(f, name):
    def run():
        if glass_here():
            return f()
        settings_open()
        press(name, "toggle") if name == "theme.solid" else press(name, "slide", at=0.9)
        expect(wait(lambda: value_of(config(), name) is not None, 3), "config.toml did not change")
        raise NotHere("o Windows da nuvem não desenha transparência")

    return run


CHECKS["theme.solid"] = (translucent(lambda: differ("theme.solid", [True, False], whole, 0.03, by=3), "theme.solid"), {})


@check("theme.follow_windows")
def follow():
    path = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"

    def light(on):
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, path) as k:
            for n in ("AppsUseLightTheme", "SystemUsesLightTheme"):
                winreg.SetValueEx(k, n, 0, winreg.REG_DWORD, int(on))
        u32.SendMessageTimeoutW(0xFFFF, 0x001A, 0, "ImmersiveColorSet", 2, 1000, None)
        time.sleep(2.5)

    light(True)
    try:
        differ("theme.follow_windows", [False, True], whole, 0.05)
        light(False)
        dark = look("theme.follow_windows", "Windows escuro", whole())
        light(True)
        bright = look("theme.follow_windows", "Windows claro", whole())
        expect(changed(dark, bright) > 0.05, "Lunar did not follow Windows from dark to light")
        return "ligado, acompanha o Windows claro e escuro na hora"
    finally:
        light(False)


def number(name, see=None, least=0.0004, measure=None, by=14):
    """− and + and the track, with an effect at both ends."""

    def run():
        default = value_of(config(), name)
        press(name, "step", "+")
        up = wait(lambda: (v := value_of(config(), name)) is not None and v != default and v, 3)
        expect(up is not None and up is not False, "+ changed nothing")
        press(name, "step", "-")
        down = wait(lambda: (v := value_of(config(), name)) is not None and not same(v, up) and (v, ), 3)
        expect(down and down[0] < up, "− did not go down")
        ends, pictures, sizes = [], [], []
        for at in (0.03, 0.97):
            before = value_of(config(), name)
            press(name, "slide", at=at)
            expect(wait(lambda: value_of(config(), name) != before, 3), "the track changed nothing")
            ends.append(value_of(config(), name))
            park()
            time.sleep(1.3)
            if see:
                pictures.append(look(name, str(ends[-1]), see()))
            if measure:
                sizes.append(measure())
        expect(ends[0] < ends[1], f"the ends of the track give {ends}")
        if see:
            expect(changed(*pictures, by) > least, f"nothing changed on screen between {ends[0]} and {ends[1]}")
        if measure:
            expect(sizes[0] != sizes[1], f"measured {sizes} at {ends}")
        extra = f", medido {sizes[0]} e {sizes[1]}" if sizes else ""
        return f"menos, mais e trilho de {ends[0]} a {ends[1]}{extra}"

    return run


CHECKS["theme.glass"] = (translucent(number("theme.glass", whole, 0.03, by=3), "theme.glass"), {})
CHECKS["dock.scale"] = (number("dock.scale", dock, 0.002), {})

# Dock
visual("dock.position", ["left", "right", "bottom"], whole, 0.005)
visual("dock.mode", ["attached", "floating"], dock)
visual("dock.shape", ["rounded", "square", "pill"], dock)
visual("dock.layout", ["windows10", "windows10-centered", "windows11", "lunar"], dock)
visual("dock.stretch", [True, False], dock)
visual("dock.icon_style", ["tinted", "mono", "normal"], dock)
visual("dock.icon_base", [False, True], dock)
visual("dock.power_button", [False, True], dock)
visual("dock.trash", [False, True], dock)


def on_dock():
    """The dock with the mouse on it."""
    w, h = screen_size()
    move(w // 2, h - 30)
    time.sleep(0.3)
    move(*dock_icon())
    time.sleep(1.2)
    return dock()


def with_notepad(f):
    def run():
        p, h = notepad()
        try:
            settings_open()
            return f()
        finally:
            close(p, h)

    return run


CHECKS["dock.highlight"] = (
    lambda: differ("dock.highlight", ["subtle", "lift", "glow", "windows", "none", "magnify"], on_dock, 0.0002),
    {},
)
CHECKS["dock.magnification"] = (number("dock.magnification", on_dock, 0.001), {"dock__highlight": "magnify"})
visual("dock.labels", [False, True], on_dock, 0.0002)
CHECKS["dock.indicator"] = (with_notepad(lambda: differ("dock.indicator", ["line", "dot"], dock, 0.00002)), {})
CHECKS["dock.divider"] = (with_notepad(lambda: differ("dock.divider", [False, True], dock, 0.00002)), {})


@check("dock.previews")
def previews():
    p, h = notepad()
    try:
        w, sh = screen_size()

        def shows():
            for x in range(w // 2 - 330, w // 2 + 330, 26):
                move(x, sh - 36)
                if wait(lambda: visible(lunar("Previews")), 0.9):
                    return True
            return False

        for on in (False, True):
            choose("dock.previews", on)
            got = shows()
            look("dock.previews", str(on), dock())
            park()
            time.sleep(1)
            expect(got == on, f"previews {'did not show' if on else 'showed'} with the option {'on' if on else 'off'}")
        return "a miniatura abre ligada e não abre desligada"
    finally:
        close(p, h)


@check("dock.hide_when_covered")
def covered():
    p, h = notepad(maximized=True)
    try:
        for on in (False, True):
            choose("dock.hide_when_covered", on)
            command("settings-hide", 0.5)
            u32.ShowWindow(h, 3)
            u32.SetForegroundWindow(h)
            park()
            time.sleep(3)
            look("dock.hide_when_covered", str(on), dock())
        a, b = [s for _, s in SHOTS["dock.hide_when_covered"][-2:]]
        expect(changed(a, b) > 0.005, "the dock looks the same over a maximized window")
        sw, sh = screen_size()
        move(sw // 2, sh - 1)
        time.sleep(1.5)
        back = look("dock.hide_when_covered", "mouse na borda", dock())
        expect(changed(b, back) > 0.005, "the dock did not come back at the edge")
        return "some sob a janela maximizada e volta com o mouse na borda"
    finally:
        close(p, h)


@check("dock.autohide")
def autohide():
    differ("dock.autohide", [True, False], dock, 0.005)
    choose("dock.autohide", True)
    park()
    time.sleep(2)
    hidden = dock()
    w, h = screen_size()
    move(w // 2, h - 1)
    time.sleep(1.5)
    expect(changed(hidden, dock()) > 0.005, "the dock did not come back at the edge")
    return "some sozinha e volta com o mouse na borda"


# Only for a dock that stays: one that hides has nothing to reserve.
@check("dock.reserve_space", dock__hide_when_covered=False)
def reserve():
    got = {}
    for on in (True, False):
        choose("dock.reserve_space", on)
        time.sleep(1.5)
        got[on] = work_area()[3]
    expect(got[True] < got[False], f"work area bottom {got}")
    return f"a área das janelas maximizadas termina em {got[True]} ligada e em {got[False]} desligada"


needs_pc("dock.this_display_only", "precisa de dois monitores", [False, True])
needs_pc("dock.badges", "precisa de um app com contador real (WhatsApp, Teams)", [False, True])

# Top bar
def tip_leaves():
    """The label under an item goes away with the mouse, also after a menu of
    the bar was open while the mouse left it."""
    tip, menu = lunar("Tip"), lunar("Menu")
    w, _ = screen_size()

    def comes_and_goes(x, when):
        move(x, 14)
        expect(wait(lambda: visible(tip), 4), f"no label {when}")
        park()
        expect(wait(lambda: not visible(tip), 4), f"the label stayed {when}")

    comes_and_goes(w // 2, "on the clock")
    move(w - 24, 14)
    time.sleep(0.2)
    u32.mouse_event(0x0008, 0, 0, 0, 0)
    u32.mouse_event(0x0010, 0, 0, 0, 0)
    expect(wait(lambda: visible(menu), 4), "the bell's menu did not open")
    park()
    time.sleep(0.5)
    key("esc")
    expect(wait(lambda: not visible(menu), 4), "the bell's menu did not close")
    comes_and_goes(w // 2, "on the clock after a menu")
    comes_and_goes(w - 24, "on the bell after a menu")


# With the clock in the middle, the island has to let go of the bar too.
@check("topbar.enabled", topbar__center=["clock"], topbar__right=["quick", "notifications"])
def topbar():
    got = []
    mark = LogMark()
    for on in (False, True):
        choose("topbar.enabled", on)
        time.sleep(1)
        got.append((visible(lunar("TopBar")), work_area()[1]))
        look("topbar.enabled", str(on), bar())
    expect(got[0][0] is False and got[1][0] is True, f"bar window visible: {got}")
    complaints = [line for line in mark.new().splitlines() if "WARN: island" in line]
    expect(not complaints, f"the island complained: {complaints}")
    tip_leaves()
    return "a janela da barra some e volta, com o espaço dela, e a descrição dos itens some com o mouse"


visual("topbar.background", [False, True], bar, 0.02)
for part in ("left", "center", "right", "clock_with", "tray_items"):

    def order(name="topbar." + part):
        pictures = [look(name, "antes", bar())]
        press(name, "add")
        time.sleep(0.6)
        # The first line is the menu's title, which the arrows stop at too.
        key("down")
        key("down")
        key("enter")
        added = wait(lambda: len(value_of(config(), name) or []) and value_of(config(), name), 3)
        expect(added, "nothing was added")
        park()
        time.sleep(1.2)
        pictures.append(look(name, "com " + added[-1], bar()))
        press(name, "chip", str(len(added) - 1))
        time.sleep(0.6)
        # Remove is the last entry of the item's menu.
        u32.keybd_event(0x26, 0, 0, 0)
        u32.keybd_event(0x26, 0, 2, 0)
        key("enter")
        gone = wait(lambda: len(value_of(config(), name)) < len(added), 3)
        expect(gone, "the item was not removed")
        return f"adicionou {added[-1]} pelo + e tirou pelo menu do item"

    CHECKS["topbar." + part] = (order, {})


@check("topbar.clock_with_hover", topbar__left=[], topbar__right=["clock"], topbar__clock_with=["weather", "clipboard", "agenda"])
def clock_hover():
    differ("topbar.clock_with_hover", [True, False], bar, 0.0002)
    choose("topbar.clock_with_hover", True)
    park()
    time.sleep(1)
    alone = bar()
    w, _ = screen_size()
    move(w - 40, 14)
    time.sleep(1.5)
    shown = look("topbar.clock_with_hover", "mouse no relógio", bar())
    expect(changed(alone, shown) > 0.0002, "nothing showed with the mouse over the clock")
    return "os itens só aparecem com o mouse no relógio"


visual("topbar.clock_hours", ["12", "24"], bar, 0.0001, topbar__left=[])


@check("topbar.show_seconds", topbar__left=[])
def seconds():
    differ("topbar.show_seconds", [True, False], bar, 0.00005)
    choose("topbar.show_seconds", True)
    park()
    a = bar()
    time.sleep(1.4)
    expect(changed(a, bar()) > 0, "the seconds do not move")
    return "os segundos aparecem e andam"


for part in ("clock_weekday", "clock_day", "clock_month", "clock_year", "clock_long_names"):
    visual("topbar." + part, [True, False, True], bar, 0.00005, topbar__left=[])
visual("topbar.show_cpu", [True, False, True], bar, 0.0001, topbar__left=["stats"])
visual("topbar.show_ram", [True, False, True], bar, 0.0001, topbar__left=["stats"])
visual("topbar.stats_graph", [True, False, True], bar, 0.0001, topbar__left=["stats"])


def old_tray():
    """Whether Explorer still keeps its tray in a toolbar, as Windows 10 does."""
    tray = u32.FindWindowW("Shell_TrayWnd", None)
    while tray and not u32.FindWindowExW(tray, None, "TrayNotifyWnd", None):
        tray = u32.FindWindowExW(None, tray, "Shell_TrayWnd", None)
    pager = u32.FindWindowExW(u32.FindWindowExW(tray, None, "TrayNotifyWnd", None), None, "SysPager", None) if tray else 0
    return bool(pager and u32.FindWindowExW(pager, None, "ToolbarWindow32", None))


def with_tray(f, changing=False):
    def run():
        if not old_tray():
            raise NotHere("a bandeja deste Windows não é a do Windows 10")
        p = tray_app(changing)
        try:
            return f()
        finally:
            p.kill()
            time.sleep(1)

    return run


# Nothing else on the bar, so that only the tray can change it.
TRAY = {"topbar__left": [], "topbar__center": [], "topbar__right": ["tray"], "topbar__clock_with": []}

CHECKS["topbar.tray_icons"] = (
    with_tray(lambda: differ("topbar.tray_icons", [False, True], bar, 0.00005)),
    TRAY,
)
CHECKS["topbar.tray_drawer"] = (
    with_tray(lambda: differ("topbar.tray_drawer", [False, True, False], bar, 0.00005)),
    {**TRAY, "topbar__tray_icons": True},
)


def reveal():
    got = {}
    for on in (True, False):
        choose("topbar.tray_reveal", on)
        park()
        time.sleep(4)
        base, most = bar(), 0.0
        for _ in range(40):
            time.sleep(0.4)
            pic = bar()
            if (share := changed(base, pic)) > most:
                most = share
                top = pic
        got[on] = most
        if most:
            look("topbar.tray_reveal", str(on), top)
    expect(got[True] > got[False] * 1.5 and got[True] > 0.00005, f"changes seen on the bar: {got}")
    return "o ícone que muda sai da gaveta por instantes, só com a opção ligada"


CHECKS["topbar.tray_reveal"] = (
    with_tray(reveal, True),
    {**TRAY, "topbar__tray_icons": True, "topbar__tray_drawer": True},
)

# Island
def island():
    w, _ = screen_size()
    return grab((w // 2 - 300, 0, w // 2 + 300, 130))


def island_on():
    got = []
    for on in (False, True):
        choose("island.enabled", on)
        time.sleep(1.2)
        got.append(visible(lunar("Island")))
        look("island.enabled", str(on), island())
    expect(got == [False, True], f"island window visible: {got}")
    return "a janela da ilha some e volta"


SONG = ("Bohemian Rhapsody", "Queen", "A Night at the Opera")


def player(song=SONG):
    """Edge playing a tone with a song's name, as Windows sees any player."""
    page = OUT / "song.html"
    title, artist, album = song
    page.write_text(
        """<title>Song</title><audio id=a loop></audio><script>
const n=44100*20,b=new ArrayBuffer(44+n*2),v=new DataView(b),t=(o,s)=>[...s].forEach((c,i)=>v.setUint8(o+i,c.charCodeAt(0)));
t(0,'RIFF');v.setUint32(4,36+n*2,1);t(8,'WAVEfmt ');v.setUint32(16,16,1);v.setUint16(20,1,1);v.setUint16(22,1,1);
v.setUint32(24,44100,1);v.setUint32(28,88200,1);v.setUint16(32,2,1);v.setUint16(34,16,1);t(36,'data');v.setUint32(40,n*2,1);
for(let i=0;i<n;i++)v.setInt16(44+i*2,Math.sin(i/20)*3000,1);
a.src=URL.createObjectURL(new Blob([b],{type:'audio/wav'}));
navigator.mediaSession.metadata=new MediaMetadata({title:'TITLE',artist:'ARTIST',album:'ALBUM'});
a.play();</script>"""
        .replace("TITLE", title)
        .replace("ARTIST", artist)
        .replace("ALBUM", album),
        "utf-8",
    )
    edge = Path(os.environ["ProgramFiles(x86)"]) / r"Microsoft\Edge\Application\msedge.exe"
    p = subprocess.Popen(
        [
            str(edge),
            "--autoplay-policy=no-user-gesture-required",
            "--no-first-run",
            f"--user-data-dir={(OUT / 'edge').resolve()}",
            "--app=" + page.resolve().as_uri(),
            "--window-position=20,500",
            "--window-size=300,200",
        ]
    )
    time.sleep(9)
    return p


def with_player(f, song=SONG):
    def run():
        p = player(song)
        try:
            settings_open()
            return f()
        finally:
            subprocess.run(["taskkill", "/f", "/t", "/pid", str(p.pid)], capture_output=True)
            time.sleep(1.5)

    return run


# With nothing going on the island stays away, so a song plays.
CHECKS["island.enabled"] = (with_player(island_on), {})
CHECKS["island.show_media"] = (with_player(lambda: differ("island.show_media", [True, False, True], island, 0.002)), {})


def media_place():
    differ("island.media_place", ["bar", "widgets", "both"], island, 0.0)
    a, b, c = [s for _, s in SHOTS["island.media_place"][:3]]
    expect(changed(a, b) > 0.002 and changed(b, c) > 0.002, "the island looks the same in the bar and in the widgets")
    return "a música sai da ilha em Widgets e volta em Os dois"


CHECKS["island.media_place"] = (with_player(media_place), {})

# The clock in the middle of the bar, for the island to go around.
CLOCK_MID = {"topbar__left": [], "topbar__center": ["clock"], "topbar__right": ["quick", "notifications"]}


def around_clock():
    w, _ = screen_size()

    def middle():
        """The clock alone, without the pill's ends or what is beside it."""
        return grab((w // 2 - 50, 8, w // 2 + 50, 24))

    differ("island.around_clock", [False, True], island, 0.002)
    time.sleep(5)  # The names have closed.
    base = middle()
    # The clock stays where it is without music, so its middle looks the same
    # with the card open. The card opens from a wing, below the bar.
    before = island()
    move(w // 2, 14)
    time.sleep(1.5)
    clock = look("island.around_clock", "mouse no relógio", island())
    expect(changed(below_tip(before), below_tip(clock)) < 0.01, "the card opened with the mouse on the clock")
    span = next(
        (x for x in range(w // 2 + 60, w // 2 + 260, 6) if opened(x, before)),
        None,
    )
    expect(span, "no card with the mouse on the wing beside the clock")
    look("island.around_clock", "mouse na lateral", grab((w // 2 - 320, 0, w // 2 + 320, 330)))
    expect(changed(base, middle()) < 0.1, "the open card covers the clock")
    park()
    return "o relógio fica no centro, a ilha dá a volta nele e o cartão abre embaixo, só pelas laterais"


def below_tip(shot):
    """The part of `island()` that the card reaches and a tip (the full date,
    under the clock) does not."""
    return shot.crop((0, 75, shot.width, shot.height))


def opened(x, before):
    move(x, 14)
    time.sleep(0.9)
    return changed(below_tip(before), below_tip(island())) > 0.05


CHECKS["island.around_clock"] = (with_player(around_clock), CLOCK_MID)


def names_always():
    choose("island.names_always", False)
    time.sleep(5)
    differ("island.names_always", [True, False], island, 0.002)
    return "o nome fica à vista só com a opção ligada"


CHECKS["island.names_always"] = (with_player(names_always), {**CLOCK_MID, "island__around_clock": True})


def lyrics():
    for on in (True, False):
        choose("island.lyrics", on)
        time.sleep(4)
        w, _ = screen_size()
        move(w // 2, 14)
        time.sleep(2.5)
        look("island.lyrics", str(on), grab((w // 2 - 320, 0, w // 2 + 320, 330)))
        park()
        time.sleep(1.5)
    a, b = [s for _, s in SHOTS["island.lyrics"][-2:]]
    expect(changed(a, b) > 0.0005, "the open island looks the same with and without lyrics")
    return "o botão e a letra só aparecem com a opção ligada"


UNTIMED = ("Letra De Teste", "Banda Lunar", "")
TIMED = ("Versos Compridos", "Banda Lunar", "")


def save_lyrics(song, text):
    """Puts lyrics in Lunar's cache, as LRCLIB would send them."""
    h = 0xCBF29CE484222325
    # The player's sound lasts 20 s; lengths are kept in steps of 5 s.
    for b in f"{song[0]}\x01{song[1]}\x01".lower().replace(" ", "").encode():
        h = (h ^ b) * 0x100000001B3 % 2**64
    h ^= 20 // 5
    folder = Path(os.environ["LOCALAPPDATA"]) / "Lunar" / "lyrics"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{h:016x}.lrc").write_text(text, "utf-8", newline="\n")


def untimed_lyrics():
    verses = [f"Verso {i} da letra de teste" + (", comprido o bastante para ocupar duas linhas" if i % 4 == 0 else "")
              + ("\n" if i % 6 == 0 else "") for i in range(1, 31)]
    save_lyrics(UNTIMED, "#lunar:plain\n" + "\n".join(verses))


def timed_lyrics():
    long = "um verso bem comprido (que não cabe em uma linha só do cartão de mídia) e termina aqui"
    verses = [f"[00:{i * 2:02}.000]{i + 1}: {long if i % 2 else 'um verso curto'}" for i in range(10)]
    save_lyrics(TIMED, "\n".join(verses))


def pictured(name, picture):
    """Kept whole too: the sheets are small."""
    picture.save(OUT / f"card-{name}.jpg", quality=92)
    return picture


# Half the widest card, which the pin opens, and where the pin is on it and
# on the narrow one, from the middle of the screen.
WIDE = 430
PIN_NARROW, PIN_WIDE = 167, 397


def reading():
    """Lyrics without timing scroll, and one click pins or releases the card."""
    w, _ = screen_size()
    mid = w // 2

    def card(label):
        # A sheet of captures for each look.
        return look(f"island.lyrics-{label.split()[0]}", label, grab((mid - WIDE, 0, mid + WIDE, 360)))

    def corner(at):
        return (WIDE + at - 17, 5, WIDE + at + 18, 45)

    for theme in ("classic", "luar", "eclipse"):
        prepare(theme__look=theme)
        park()
        time.sleep(1.5)
        closed = card(f"{theme} fechado")
        move(mid, 14)
        time.sleep(2.5)
        opened = card(f"{theme} sem sincronia")
        expect(changed(closed, opened) > 0.03, "the card did not open")
        move(mid, 220)
        for _ in range(4):
            wheel(-1)
            time.sleep(0.15)
        time.sleep(0.6)
        rows = (WIDE - 190, 178, WIDE + 190, 285)
        expect(changed(opened.crop(rows), card(f"{theme} rolado").crop(rows)) > 0.005, "the lyrics did not scroll")
        move(mid + PIN_NARROW, 26)
        time.sleep(0.6)
        hover = card(f"{theme} mouse no fixar")
        expect(changed(opened.crop(corner(PIN_NARROW)), hover.crop(corner(PIN_NARROW))) > 0.02, "the pin does not light up under the mouse")
        click(mid + PIN_NARROW, 26)
        time.sleep(0.8)
        pinned = pictured(f"{theme}-sem-sincronia", card(f"{theme} fixado"))
        side = (WIDE + 200, 10, WIDE + 370, 190)
        expect(changed(hover.crop(side), pinned.crop(side)) > 0.05, "the pinned card is not wider")
        move(mid + 200, 100)
        # Up: the song may be at the end of the text.
        wheel(5)
        time.sleep(0.8)
        expect(changed(pinned.crop(side), card(f"{theme} fixado rolado").crop(side)) > 0.005, "the wide page did not scroll")
        park()
        time.sleep(1.8)
        kept = card(f"{theme} fixado sem mouse")
        expect(changed(closed, kept) > 0.03, "one click on the pin did not keep the card open")
        click(mid + PIN_WIDE, 26)
        park()
        time.sleep(1.8)
        gone = card(f"{theme} solto")
        expect(changed(closed, gone) < 0.03, "one click on the pin did not release the card")


def singing():
    """Synced lines show whole, and the pinned card opens a page of them."""
    w, _ = screen_size()
    mid = w // 2
    prepare(theme__look="eclipse")
    park()
    time.sleep(1.5)

    def card(label):
        return look("island.lyrics-sincronizada", label, grab((mid - WIDE, 0, mid + WIDE, 360)))

    move(mid, 14)
    time.sleep(2.5)
    pictured("sincronizada", card("aberto"))
    time.sleep(2)
    card("aberto, verso seguinte")
    click(mid + PIN_NARROW, 26)
    time.sleep(1)
    page = (WIDE - 10, 10, WIDE + 370, 190)
    a = pictured("sincronizada-fixado", card("fixado"))
    time.sleep(2.2)
    b = pictured("sincronizada-fixado-2", card("fixado, verso seguinte"))
    expect(changed(a.crop(page), b.crop(page)) > 0.01, "the page did not follow the song")
    move(mid + 200, 100)
    # One of the ways has room, wherever the song is.
    shares = []
    for turn in (-4, 8):
        wheel(turn)
        time.sleep(0.8)
        c = pictured("sincronizada-rolada", card(f"fixado, roda {turn}"))
        shares.append(changed(b.crop(page), c.crop(page)))
    expect(max(shares) > 0.02, f"the synced page did not scroll: {shares}")
    click(mid + PIN_WIDE, 26)
    park()
    time.sleep(1.8)
    card("solto")


def all_lyrics():
    said = with_player(lyrics)()
    untimed_lyrics()
    with_player(reading, UNTIMED)()
    timed_lyrics()
    with_player(singing, TIMED)()
    return said + "; sem sincronização ela rola, e um clique no alfinete fixa e alarga o cartão, outro solta"


CHECKS["island.lyrics"] = (all_lyrics, {})
needs_battery("island.show_battery", "precisa de um notebook com bateria", [False, True])


def toast():
    script = r"""
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null
$x = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent(1)
$t = $x.GetElementsByTagName('text'); $t.Item(0).AppendChild($x.CreateTextNode('Teste do Lunar')) | Out-Null
$app = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($x))
"""
    subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, timeout=60)


def toast_seen(name, label):
    time.sleep(4)
    before = island()
    most, best = 0.0, before
    toast()
    for _ in range(16):
        pic = island()
        if (share := changed(before, pic)) > most:
            most, best = share, pic
        time.sleep(0.3)
    look(name, label, best)
    time.sleep(6)
    return most


@check("island.show_notifications")
def notifications():
    if re.search(r"island: notifications off", log_text()):
        for v in (False, True):
            choose("island.show_notifications", v)
        raise NotHere("o Windows da nuvem não libera o acesso às notificações")
    got = {}
    for on in (True, False):
        choose("island.show_notifications", on)
        got[on] = toast_seen("island.show_notifications", str(on))
    expect(got[True] > 0.01 and got[False] < 0.005, f"island changes with a notification: {got}")
    return "a notificação de outro app aparece na ilha só com a opção ligada"


def windows_indicator():
    """Windows 10's own volume and brightness indicator: (window, on screen)."""
    u32.FindWindowExW.restype = wintypes.HWND
    u32.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
    host = None
    while host := u32.FindWindowExW(None, host, "NativeHWNDHost", None):
        if u32.FindWindowExW(host, None, "DirectUIHWND", None):
            h = wintypes.HWND(host)
            return host, bool(u32.IsWindowVisible(h)) and not u32.IsIconic(h)
    return None, False


def show_windows_indicator():
    """Asks Explorer to show its volume indicator, as a volume key does on a
    PC with a sound device (the runners have none)."""

    def guid(text):
        return (ctypes.c_byte * 16).from_buffer_copy(uuid.UUID(text).bytes_le)

    def call(this, index, *args):
        table = ctypes.cast(this, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
        kinds = [ctypes.c_void_p] + [type(a) if isinstance(a, ctypes._SimpleCData) else ctypes.c_void_p for a in args]
        return ctypes.WINFUNCTYPE(ctypes.c_long, *kinds)(table[index])(this, *args)

    ole = ctypes.OleDLL("ole32")
    ole.CoInitialize(None)
    shell, flyouts = ctypes.c_void_p(), ctypes.c_void_p()
    immersive_shell = guid("c2f03a33-21f5-47fa-b4bb-156362a2f239")
    service_provider = guid("6d5140c1-7436-11ce-8034-00aa006009fa")
    flyout_display = guid("41f9d2fb-7834-4ab6-8b1b-73e74064b465")
    ole.CoCreateInstance(immersive_shell, None, 4, service_provider, ctypes.byref(shell))
    ref, got = ctypes.byref, -1
    asked = call(shell, 3, ref(flyout_display), ref(flyout_display), ref(flyouts))  # QueryService
    if asked == 0:
        for kind in range(4):  # The volume first; without sound it is refused.
            got = call(flyouts, 3, ctypes.c_int(kind), ctypes.c_uint(0))
            if got == 0:
                break
        call(flyouts, 2)
    call(shell, 2)
    if got == 0:
        return f"flyout {kind}"
    # Refused: show the window with the call Explorer itself uses.
    host, _ = windows_indicator()
    expect(host, f"no indicator window ({asked & 0xFFFFFFFF:#x}, {got & 0xFFFFFFFF:#x})")
    u32.ShowWindow(wintypes.HWND(host), 8)
    return f"ShowWindow ({asked & 0xFFFFFFFF:#x}, {got & 0xFFFFFFFF:#x})"


@check("island.show_volume")
def levels():
    if sys.getwindowsversion().build >= 22620:
        for v in (False, True):
            choose("island.show_volume", v)
        raise NotHere("o indicador original só é escondido no Windows 10")

    def seen(label):
        """In how many of 20 looks Windows' indicator was on the screen."""
        how.add(show_windows_indicator())
        count = 0
        for i in range(20):
            count += windows_indicator()[1]
            if i == 5:
                look("island.show_volume", label, grab((0, 0, 500, 300)))
            time.sleep(0.1)
        time.sleep(4)
        host, on_screen = windows_indicator()
        if on_screen:  # Shown by this check: Explorer will not hide it.
            u32.ShowWindow(wintypes.HWND(host), 0)
        return count

    how, got = set(), {}
    for on in (False, True, False, True):
        choose("island.show_volume", on)
        time.sleep(1)
        got.setdefault(on, []).append(seen(str(on)))
    expect(all(got[False]), f"Windows' indicator shows with the option off: {got}, {how}")
    expect(not any(got[True]), f"Windows' indicator stays hidden with it on: {got}, {how}")
    return f"o indicador do Windows some com a opção ligada e volta sem ela: {got}, {how}"


@check("island.replace_banners")
def banners():
    path = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings"

    def silenced():
        found = 0
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as k:
                i = 0
                while True:
                    try:
                        with winreg.OpenKey(k, winreg.EnumKey(k, i)) as app:
                            try:
                                found += winreg.QueryValueEx(app, "ShowBanner")[0] == 0
                            except OSError:
                                pass
                        i += 1
                    except OSError:
                        return found
        except OSError:
            return found

    toast()  # An app Windows knows.
    got = {}
    for on in (True, False):
        choose("island.replace_banners", on)
        time.sleep(3)
        got[on] = silenced()
    expect(got[True] > got[False], f"apps with their banner off: {got}")
    return f"desliga o aviso do Windows de {got[True]} app(s) e devolve ao desligar"


def tips_and_panels():
    """A tip shows for an item of the bar, and not over an open panel."""
    tip = lunar("Tip")
    w, _ = screen_size()
    s = scale()
    park()
    time.sleep(0.8)
    # The network icon, left of the volume and the bell.
    move(w - 85 * s, 14 * s)
    alone = wait(lambda: visible(tip), 3)
    park()
    time.sleep(0.8)
    command("controls", 1.5)
    move(w - 85 * s, 14 * s)
    time.sleep(1.5)
    covered = visible(tip)
    look("shell.respect_do_not_disturb", "dica com a central aberta", whole())
    command("controls-hide", 0.8)
    park()
    expect(alone, "no tip under the bar's network icon")
    expect(not covered, "a tip shows over the control center")


@check("shell.respect_do_not_disturb")
def quiet():
    tips_and_panels()
    settings_open()
    path = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings"
    name = "NOC_GLOBAL_SETTING_TOASTS_ENABLED"
    got = {}
    try:
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, path) as k:
            winreg.SetValueEx(k, name, 0, winreg.REG_DWORD, 0)
        for on in (True, False):
            choose("shell.respect_do_not_disturb", on)
            time.sleep(4)
            before = island()
            most, best = 0.0, before
            COMMAND.write_text("notify-app")
            for _ in range(18):
                pic = island()
                if (share := changed(before, pic)) > most:
                    most, best = share, pic
                time.sleep(0.25)
            look("shell.respect_do_not_disturb", str(on), best)
            got[on] = most
            time.sleep(6)
    finally:
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, path) as k:
            winreg.DeleteValue(k, name)
    expect(got[False] > 0.01 and got[True] < got[False] / 3, f"island changes: {got}")
    return "com o Não perturbe ligado, a ilha fica quieta só com a opção ligada"


# Start menu
def start_menu():
    command("start", 2.0)
    h = window(lunar("Start"))
    expect(visible(lunar("Start")), "the Start menu did not open")
    pic = grab(bounds(h))
    command("start-hide", 0.8)
    settings_open()
    return pic


def start_style():
    seen = differ("start.style", ["phases", "bismuth", "orbit"], start_menu, 0.02)
    # Bismuth's "Session" button, at the bottom right, opens a menu over it.
    choose("start.style", "bismuth")
    command("start", 2.0)
    _, _, r, b = panel(window(lunar("Start")))
    s = scale()
    click(r - 56 * s, b - 30 * s)
    menu = lunar("Menu")
    opened = wait(lambda: visible(menu), 3)
    time.sleep(0.6)
    look("start.style", "Sessão", whole())
    windows = visible("#32768")
    bottom = bounds(window(menu))[3] if opened else 0
    key("esc")
    time.sleep(0.6)
    still = visible(lunar("Start"))
    command("start-hide", 0.8)
    settings_open()
    expect(opened and not windows, "Session did not open Lunar's menu")
    expect(bottom <= b - 40 * s, "the session menu covers its button")
    expect(still, "closing the session menu closed the Start menu")
    return seen


CHECKS["start.style"] = (start_style, {})
visual("start.tint", ["graphite", "midnight", "#7A121A", "plum", "forest", "espresso", "default"], start_menu, 0.3, DARK)
CHECKS["start.tint_opacity"] = (number("start.tint_opacity", start_menu, 0.02), {"start__tint": "#7A121A"})


@check("start.recommended")
def recommended():
    p, h = notepad("recente")
    os.startfile(str((OUT / "recente.txt").resolve()))
    time.sleep(3)
    close(p, h)
    return differ("start.recommended", [False, True], start_menu, 0.001)


@check("start.show_dock", dock__autohide=True)
def dock_with_start():
    for on in (False, True):
        choose("start.show_dock", on)
        park()
        time.sleep(1.5)
        command("start", 2.0)
        look("start.show_dock", str(on), dock())
        command("start-hide", 1)
        settings_open()
    a, b = [s for _, s in SHOTS["start.show_dock"][-2:]]
    expect(changed(a, b) > 0.003, "the dock looks the same with the menu open")
    return "com a dock escondida, ela aparece junto com o menu só com a opção ligada"


# Search and clipboard
def launcher(query):
    def see():
        command("launcher", 1.5)
        h = window(lunar("Launcher"))
        expect(visible(lunar("Launcher")), "the launcher did not open")
        for ch in query:
            u32.PostMessageW(h, 0x0102, ord(ch), 0)
            time.sleep(0.05)
        time.sleep(1.5)
        pic = grab(bounds(h))
        command("launcher-hide", 0.6)
        settings_open()
        return pic

    return see


visual("launcher.web_search", [False, True], launcher("lunar"), 0.002)


@check("launcher.recent_files")
def recent_files():
    p, h = notepad("zebralunar")
    os.startfile(str((OUT / "zebralunar.txt").resolve()))
    time.sleep(3)
    close(p, h)
    return differ("launcher.recent_files", [False, True], launcher(""), 0.002)


CHECKS["launcher.max_results"] = (number("launcher.max_results", launcher("a"), 0.002), {})


def copy_text(text):
    subprocess.run(["powershell", "-NoProfile", "-Command", f"Set-Clipboard '{text}'"], capture_output=True)
    time.sleep(1.2)


def copy_image():
    script = (
        "Add-Type -AssemblyName System.Windows.Forms, System.Drawing;"
        "$b = New-Object System.Drawing.Bitmap 160,120; $g = [System.Drawing.Graphics]::FromImage($b);"
        "$g.Clear([System.Drawing.Color]::OrangeRed); [System.Windows.Forms.Clipboard]::SetImage($b)"
    )
    subprocess.run(["powershell", "-STA", "-NoProfile", "-Command", script], capture_output=True)
    time.sleep(1.5)


def win_v():
    key("win", "v")
    shown = bool(wait(lambda: visible(lunar("Launcher")), 2))
    time.sleep(0.8)
    pic = grab(bounds(window(lunar("Launcher")))) if shown else None
    command("launcher-hide", 0.5)
    key("esc")
    settings_open()
    return shown, pic


@check("clipboard.enabled")
def clipboard():
    copy_text("lunar um")
    got = {}
    for on in (False, True):
        choose("clipboard.enabled", on)
        got[on], pic = win_v()
        if pic:
            look("clipboard.enabled", str(on), pic)
    expect(got == {False: False, True: True}, f"Win+V opened Lunar's history: {got}")
    return "Win + V abre o histórico do Lunar só com ele ligado"


@check("clipboard.win_v")
def clipboard_keys():
    copy_text("lunar dois")
    got = {}
    for on in (False, True):
        choose("clipboard.win_v", on)
        got[on], pic = win_v()
        if pic:
            look("clipboard.win_v", str(on), pic)
    expect(got == {False: False, True: True}, f"Win+V opened Lunar's history: {got}")
    return "Win + V passa a abrir o histórico do Lunar"


@check("clipboard.images", clipboard__images=False)
def clipboard_images():
    pictures = []
    for on in (False, True):
        choose("clipboard.images", on)
        copy_text("lunar tres")
        copy_image()
        shown, pic = win_v()
        expect(shown, "the history did not open")
        pictures.append(look("clipboard.images", str(on), pic))
    expect(changed(*pictures) > 0.002, "the copied picture made no difference")
    return "a imagem copiada entra no histórico só com a opção ligada"


@check("clipboard.persist")
def clipboard_persist():
    got = {}
    for on in (False, True):
        choose("clipboard.persist", on)
        copy_text(f"lunar guardado {on}")
        time.sleep(2)
        got[on] = CLIPBOARD.exists() and f"lunar guardado {on}" in CLIPBOARD.read_text("utf-8", "replace")
    expect(got == {False: False, True: True}, f"the copied text is in the saved history: {got}")
    return "o histórico só vai para o disco com a opção ligada"


# Screen saver and lock screen
SAVER = lunar("ScreenSaver")
SAVER_ON = {"screensaver__enabled": True, "screensaver__lock": False}


def windows_saver():
    """The screen saver in Windows' settings: program, active, secure, seconds."""
    got = []
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\Desktop") as k:
        for name in ("SCRNSAVE.EXE", "ScreenSaveActive", "ScreenSaverIsSecure", "ScreenSaveTimeOut"):
            try:
                got.append(winreg.QueryValueEx(k, name)[0])
            except FileNotFoundError:
                got.append(None)
    return got


def lunar_saver():
    return "lunar-ui.exe" in (windows_saver()[0] or "").lower()


def leave_saver(how=lambda: key("esc")):
    how()
    expect(wait(lambda: not window(SAVER), 4), "the screen saver did not close")
    time.sleep(0.6)


def saver_at(seconds, watch=None):
    """The screen `seconds` into the scene."""
    p = subprocess.Popen([PROC.args[0], "/s", "--at", str(seconds)])
    try:
        expect(wait(lambda: visible(SAVER), 10), "the screen saver did not show")
        time.sleep(1.5)
        pic = grab()
        if watch:
            watch(p)
        leave_saver()
        expect(wait(lambda: p.poll() is not None, 4), "its process did not end")
        return pic
    finally:
        p.kill()


class Times(ctypes.Structure):
    _fields_ = [(n, ctypes.c_ulonglong) for n in ("created", "exited", "kernel", "user")]


def cpu_seconds(p):
    t = Times()
    at = [ctypes.byref(t, getattr(Times, n).offset) for n, _ in Times._fields_]
    ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(int(p._handle)), *at)
    return (t.kernel + t.user) / 1e7


def handles():
    """Handles are pointers: ctypes would cut them."""
    for f in (u32.CreateDesktopW, u32.OpenInputDesktop, u32.GetThreadDesktop):
        f.restype = ctypes.c_void_p
    for f in (u32.SwitchDesktop, u32.SetThreadDesktop, u32.CloseDesktop):
        f.argtypes = [ctypes.c_void_p]
    u32.GetUserObjectInformationW.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]


def desktop_name(desk):
    buf = ctypes.create_unicode_buffer(100)
    u32.GetUserObjectInformationW(desk, 2, buf, 200, None)
    return buf.value


def on_desktop(desk, work):
    """Runs `work` on a thread of its own that lives on `desk`."""
    got = []

    def run():
        ok = u32.SetThreadDesktop(desk)
        try:
            got.append(work() if ok else Failed(f"no access to the desktop {desktop_name(desk)}"))
        except Exception as e:  # noqa: BLE001 - raised again below
            got.append(e)

    t = threading.Thread(target=run)
    t.start()
    t.join(40)
    expect(got, "nothing came back from the other desktop")
    if isinstance(got[0], Exception):
        raise got[0]
    return got[0]


def opened_by_windows():
    """Windows opens the screen saver as it does after the idle time, on the
    desktop it chooses."""
    handles()
    park()
    u32.PostMessageW(window("Shell_TrayWnd") or window("Progman"), 0x0112, 0xF140, 0)
    time.sleep(5)
    desk = u32.OpenInputDesktop(0, False, 0x10000000)
    expect(desk, "the desktop in front is not the user's")

    def work():
        expect(wait(lambda: visible(SAVER), 8), f"no screen saver on the desktop {desktop_name(desk)}")
        time.sleep(1)
        look("screensaver.enabled", "aberto pelo Windows", grab())
        # A bumped desk is not someone coming back.
        u32.mouse_event(0x0001, 2, 0, 0, 0)
        time.sleep(1)
        expect(visible(SAVER), "it closed with a nudge of the mouse")
        u32.mouse_event(0x0001, 200, 200, 0, 0)
        expect(wait(lambda: not window(SAVER), 5), "it did not close with the mouse")

    try:
        on_desktop(desk, work)
    finally:
        script = "Get-CimInstance Win32_Process -Filter \"Name='lunar-ui.exe'\" | ? { $_.CommandLine -match ' /s' } | % { Stop-Process -Id $_.ProcessId -Force }"
        subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True)
        name = desktop_name(desk)
        time.sleep(2)
        u32.CloseDesktop(desk)
    return name


@check("screensaver.enabled", screensaver__lock=False)
def saver_on():
    before = windows_saver()
    choose("screensaver.enabled", True)
    expect(wait(lunar_saver, 8), f"Windows has {windows_saver()}")
    time.sleep(1)
    set_now = windows_saver()
    expect(set_now[1:] == ["1", "0", "300"], f"Windows has {set_now}")
    opened = opened_by_windows()
    choose("screensaver.enabled", False)
    expect(wait(lambda: windows_saver() == before, 8), f"{before} became {windows_saver()}")
    return f"registrado no Windows e devolvido ao desligar; aberto pelo Windows na área {opened} e fechado com o mouse"


@check("screensaver.style", **SAVER_ON)
def saver_style():
    found = []

    def measure(p):
        a, first = cpu_seconds(p), grab()
        time.sleep(8)
        expect(changed(first, grab(), 4) > 0, "nothing moved in 8 s")
        used = (cpu_seconds(p) - a) / 8 * 100
        out = subprocess.run(
            ["powershell", "-NoProfile", "-Command", f"(Get-Process -Id {p.pid}).PrivateMemorySize64"],
            capture_output=True, text=True,
        ).stdout.strip()
        found.append(f"{used:.2f}% de um núcleo, {int(out or 0) / 2**20:.0f} MB")

    moments = {"horizon": (1, 170, 300), "orbit": (1, 2), "eclipse": (1, 40, 64, 137, 214, 330)}
    pictures = {}
    for style, seconds in moments.items():
        choose("screensaver.style", style)
        for at in seconds:
            pictures[style, at] = saver_at(at, measure if at == seconds[0] else None)
            look("screensaver.style-" + style, f"{style} {at} s", pictures[style, at])
        found[-1] = f"{style}: {found[-1]}"
        seen = [pictures[style, at] for at in seconds]
        for a, b in zip(seen, seen[1:]):
            expect(changed(a, b) > 0.0005, f"{style} does not move")
    for a, b in (("horizon", "orbit"), ("orbit", "eclipse")):
        expect(changed(pictures[a, 1], pictures[b, 1]) > 0.02, f"{a} and {b} look the same")
    bright = [sum(pictures["eclipse", at].convert("L").histogram()[i] for i in range(40, 256)) for at in (1, 137)]
    expect(all(bright), f"the eclipse is black: {bright}")
    return "; ".join(found)


@check("screensaver.try", **SAVER_ON)
def saver_try():
    # Down the page, as on small screens.
    find("lockscreen.picture", "choice", "tide")
    expect(read_map()[0][3] > 0, "the page did not scroll")
    press("screensaver.try", "action")
    expect(wait(lambda: visible(SAVER), 8), "the button did not open the screen saver")
    time.sleep(1.5)
    look("screensaver.try", "aberto pelo botão", grab())
    leave_saver()
    # What closes it must not reach the settings under it.
    before = read_map()[0]

    def click_it():
        button(True)
        time.sleep(0.05)
        button(False)

    for name in ("space", "enter", "down", "click"):
        press("screensaver.try", "action")
        expect(wait(lambda: visible(SAVER), 8), "the button did not open the screen saver again")
        time.sleep(1)
        leave_saver(click_it if name == "click" else lambda: key(name))
        time.sleep(0.6)
        expect(not window(SAVER), f"{name} reached the button under it")
        expect(read_map()[0] == before, f"{name} moved the page: {before} became {read_map()[0]}")
    return "o botão abre, uma tecla ou um clique fecha e a página fica onde estava"


@check("screensaver.minutes", **SAVER_ON)
def saver_minutes():
    said = number("screensaver.minutes", measure=lambda: time.sleep(1.5) or int(windows_saver()[3]))()
    now = value_of(config(), "screensaver.minutes") * 60
    expect(int(windows_saver()[3]) == now, f"Windows waits {windows_saver()[3]} s, not {now}")
    # Windows set to turn the display off first: the row says so.
    subprocess.run(["powercfg", "/change", "monitor-timeout-ac", "4"])
    choose("screensaver.enabled", False)
    choose("screensaver.enabled", True)
    find("screensaver.minutes", "step", "+")
    look("screensaver.minutes", "a tela desliga antes", grab(bounds(window(lunar("Settings")))))
    subprocess.run(["powercfg", "/change", "monitor-timeout-ac", "0"])
    return said


def on_another_desktop():
    """The screen saver on a desktop apart, where Windows runs the ones that
    lock the PC: what it draws there."""
    name = "LunarCheck"
    handles()
    home = u32.GetThreadDesktop(ctypes.windll.kernel32.GetCurrentThreadId())
    desk = u32.CreateDesktopW(name, None, None, 0, 0x10000000, None)
    expect(desk, "no other desktop could be made")

    def look_there():
        expect(wait(lambda: visible(SAVER), 8), "it did not open on the other desktop")
        time.sleep(1.5)
        pic = grab()
        u32.PostMessageW(window(SAVER), 0x0100, 0x1B, 0)
        time.sleep(1.5)
        return pic

    class Startup(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("r", ctypes.c_wchar_p), ("desktop", ctypes.c_wchar_p)]
        _fields_ += [("rest", ctypes.c_byte * (104 - 24))]

    start = Startup(cb=104, desktop="WinSta0\\" + name)
    info = (ctypes.c_byte * 24)()
    line = ctypes.create_unicode_buffer(f'"{PROC.args[0]}" /s --at 137')
    u32.SwitchDesktop(desk)
    try:
        ok = ctypes.windll.kernel32.CreateProcessW(
            None, line, None, None, False, 0, None, None, ctypes.byref(start), ctypes.byref(info)
        )
        expect(ok, "the process did not start there")
        return on_desktop(desk, look_there)
    finally:
        u32.SwitchDesktop(home)
        u32.CloseDesktop(desk)


@check("screensaver.lock", screensaver__enabled=True)
def saver_lock():
    for on, secure in ((False, "0"), (True, "1")):
        choose("screensaver.lock", on)
        expect(wait(lambda: windows_saver()[2] == secure, 8), f"with {on} Windows has {windows_saver()}")
    # The runner has no password to come back with, so the lock itself is
    # left out; what the screen saver draws on a desktop apart is not.
    choose("screensaver.style", "horizon")
    choose("screensaver.style", "eclipse")
    apart = look("screensaver.lock", "em outra área de trabalho", on_another_desktop())
    lit = sum(apart.convert("L").histogram()[40:]) / (apart.size[0] * apart.size[1])
    expect(lit > 0.1, f"it draws nothing on the other desktop ({lit:.2%} lit)")
    return "o Windows passa a pedir a senha; o descanso desenha também na área separada"


needs_battery("screensaver.on_battery", "precisa de um notebook na bateria", [True, False])


def lock_picture():
    """The file of the lock screen's picture, as Windows tells, and its hash."""
    ask = "[Windows.System.UserProfile.LockScreen,Windows.System.UserProfile,ContentType=WindowsRuntime]::OriginalImageFile.LocalPath"
    r = subprocess.run(["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True)
    path = Path(r.stdout.strip())
    expect(path.is_file(), f"Windows tells no picture: {r.stdout} {r.stderr[:300]}")
    return f"{path}|{hashlib.md5(path.read_bytes()).hexdigest()}"


@check("lockscreen.picture")
def lock_screen():
    seen = {"windows": lock_picture()}
    print("lock screen before:", seen["windows"], flush=True)
    for name in ("ring", "blood", "crescent", "earth", "aurora", "tide", "match"):
        mark = LogMark()
        choose("lockscreen.picture", name)
        shown = {"match": "tide"}.get(name, name)
        if name != "match":
            expect(mark.saw(f"now shows {shown}", 20), "Windows did not take " + name)
        time.sleep(1)
        seen[name] = lock_picture()
        print(f"lock screen with {name}:", seen[name], flush=True)
    hashes = [v.split("|")[-1] for k, v in seen.items() if k != "match"]
    expect(len(set(hashes)) == len(hashes), f"some pictures are the same: {seen}")
    mark = LogMark()
    choose("theme.look", "eclipse")
    expect(mark.saw("now shows ring", 20), "the picture did not follow the style")
    mark = LogMark()
    choose("lockscreen.picture", "windows")
    expect(mark.saw("from before is back", 20), "the picture from before did not come back")
    time.sleep(1)
    after = lock_picture()
    print("lock screen after:", after, flush=True)
    expect(after == seen["windows"], f"{seen['windows']} became {after}")
    return "o Windows recebeu as seis imagens, combinou com o estilo e devolveu a original"


@check("lockscreen.straight_to_pin")
def straight_to_pin():
    def policy():
        try:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Policies\Microsoft\Windows\Personalization") as k:
                return winreg.QueryValueEx(k, "NoLockScreen")[0]
        except OSError:
            return None

    expect(policy() is None, "the policy was there before")
    choose("lockscreen.straight_to_pin", True)
    expect(wait(lambda: policy() == 1, 8), "Windows did not get the policy")
    choose("lockscreen.straight_to_pin", False)
    expect(wait(lambda: policy() is None, 8), "the policy stayed")
    # Seen not to work: unavailable, with the reason.
    record = CONFIG.with_name("curtain.txt")
    record.write_text(f"ours=false\nignored_by={sys.getwindowsversion().build}\n")
    try:
        command("settings-hide", 0.6)
        find("lockscreen.picture", "choice", "tide")
        wheel(-10)
        time.sleep(1)
        expect(find("lockscreen.straight_to_pin", "toggle") is None, "it still takes clicks")
        look("lockscreen.straight_to_pin", "indisponível", grab(bounds(window(lunar("Settings")))))
    finally:
        record.unlink()
        command("settings-hide", 0.6)
        settings_open()
    return "o Windows recebe a política e a perde ao desligar; onde não funciona, fica indisponível com o motivo"


# Wallpaper
WALL = {"wallpaper__enabled": True}


def wallpaper_runs():
    r = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-CimInstance Win32_Process -Filter \"Name='lunar-ui.exe'\" | ? { $_.CommandLine -match '--wallpaper' }).ProcessId"],
        capture_output=True, text=True,
    )
    return bool(r.stdout.strip())


@check("wallpaper.enabled", wallpaper__style="moon")
def wallpaper_on():
    got = []
    for on in (True, False):
        choose("wallpaper.enabled", on)
        time.sleep(4)
        got.append(wallpaper_runs())
        look("wallpaper.enabled", str(on), beside())
    a, b = [s for _, s in SHOTS["wallpaper.enabled"][-2:]]
    expect(got == [True, False], f"wallpaper process running: {got}")
    expect(changed(a, b) > 0.1, "the desktop looks the same")
    return "o fundo entra e sai, e o processo dele acaba ao desligar"


def desktop():
    time.sleep(2.5)
    command("settings-hide", 0.6)
    pic = grab()
    settings_open()
    return pic


visual("wallpaper.style", ["aurora", "gradient", "moon", "eclipse"], desktop, 0.05, **WALL)


@check("wallpaper.speed", wallpaper__enabled=True, wallpaper__style="aurora")
def wallpaper_speed():
    number("wallpaper.speed")()
    got = []
    for at in (0.02, 0.98):
        press("wallpaper.speed", "slide", at=at)
        park()
        time.sleep(3)
        a = beside()
        time.sleep(4)
        diff = ImageChops.difference(a, beside()).convert("L")
        hist = diff.histogram()
        got.append(sum(i * n for i, n in enumerate(hist)) / sum(hist))
    expect(got[1] > got[0] * 1.5, f"movement in 4 s, slowest and fastest: {got}")
    return f"o fundo se move {got[1] / max(got[0], 0.01):.0f} vezes mais no máximo do que no mínimo"


def video():
    f = OUT / "video.mp4"
    if not f.exists():
        import imageio_ffmpeg

        subprocess.run(
            [imageio_ffmpeg.get_ffmpeg_exe(), "-y", "-f", "lavfi", "-i", "testsrc=size=640x640:rate=30:duration=12",
             "-pix_fmt", "yuv420p", str(f)],
            capture_output=True, check=True,
        )
    return str(f.resolve())


@check("wallpaper.fit")
def wallpaper_fit():
    prepare(wallpaper__enabled=True, wallpaper__style="video", wallpaper__video=video(), wallpaper__optimize=False)
    time.sleep(5)
    if re.search("not playable|could not|error", LogMark("wallpaper.log").new(), re.I):
        raise NotHere("o Windows da nuvem não tocou o vídeo")

    return differ("wallpaper.fit", ["fit", "stretch", "center", "fill"], desktop, 0.05)


@check("wallpaper.optimize")
def wallpaper_light():
    prepare(wallpaper__enabled=True, wallpaper__style="video", wallpaper__video=video(), wallpaper__optimize=False)
    for on in (True, False):
        choose("wallpaper.optimize", on)
    raise NotHere("precisa de um vídeo pesado e da placa de vídeo real")


@check("wallpaper.pause_when_covered", wallpaper__enabled=True, wallpaper__style="aurora")
def wallpaper_covered():
    p, h = notepad(maximized=True)
    got = {}
    try:
        for on in (False, True):
            choose("wallpaper.pause_when_covered", on)
            time.sleep(2)
            mark = LogMark("wallpaper.log")
            u32.ShowWindow(h, 9)
            command("settings-hide", 2)
            u32.ShowWindow(h, 3)
            got[on] = mark.saw("wallpaper: paused", 7)
            settings_open()
    finally:
        close(p, h)
    expect(got == {False: False, True: True}, f"the wallpaper paused under a maximized window: {got}")
    return "pausa sob uma janela maximizada só com a opção ligada"


needs_battery("wallpaper.pause_on_battery_saver", "precisa de um notebook na economia de bateria", [False, True])
needs_battery("wallpaper.pause_on_battery", "precisa de um notebook na bateria", [True, False])

# Widgets and converter
def win_w():
    key("win", "w")
    shown = bool(wait(lambda: visible(lunar("Widgets")), 2.5))
    time.sleep(1)
    pic = grab(bounds(window(lunar("Widgets")))) if shown else None
    command("widgets-hide", 0.6)
    key("esc")
    settings_open()
    return shown, pic


# What the widgets hold during the check: the first question is answered,
# some widgets have something to show and others are still empty.
MY_WIDGETS = {
    "place": {"name": "São Paulo", "latitude": -23.55, "longitude": -46.63},
    "tasks": [
        {"id": 1, "text": "Enviar relatório", "done": False, "starred": True},
        {"id": 2, "text": "Pagar internet", "done": False},
        {"id": 3, "text": "Comprar cabo HDMI", "done": True},
    ],
    "notes": [{"id": 4, "text": "Ideias\n- Rever a barra\n- Testar os widgets"}],
    "cards": [
        {"id": 5, "text": "Capturas", "column": "todo"},
        {"id": 6, "text": "Manual", "column": "doing"},
        {"id": 7, "text": "Atalhos", "column": "done"},
    ],
    "layout": {"welcomed": True},
}


@check("widgets.central", theme__look="eclipse", theme__accent="#FF6B4A")
def central():
    widths, name = {}, lunar("Widgets")
    for on in (False, True):
        choose("widgets.central", on)
        _, pic = win_w()
        expect(pic, "Win+W did not open the widgets")
        look("widgets.central", str(on), pic)
        widths[on] = pic.size[0]
    expect(widths[True] > 1.7 * widths[False], f"the panel is not wide: {widths}")
    def keep(label, file):
        """A capture for the sheet, also saved in its own size."""
        picture = look("widgets.central", label, whole() if label == "tela" else grab(bounds(window(name))))
        picture.save(OUT / f"panel-{file}.jpg", quality=92)
        return picture

    # Every tab, edit mode and the gallery, as a person opens them.
    key("win", "w")
    expect(wait(lambda: visible(name), 2.5), "the panel did not open again")
    time.sleep(2)
    seen = []
    for tab in "12345":
        key("ctrl", tab)
        park()
        time.sleep(1.2)
        seen.append(keep(f"aba {tab}", tab))
        if tab == "1":
            keep("tela", "screen")
    expect(all(changed(a, b) > 0.01 for a, b in zip(seen, seen[1:])), "two tabs look the same")
    # The button of an empty widget opens its field.
    key("ctrl", "2")
    time.sleep(0.8)
    x, y, right, _ = bounds(window(name))
    s = scale()
    before = grab(bounds(window(name)))
    click(right - 77 * s, y + 143 * s)
    for letter in "ana":
        key(letter)
    key("space")
    for letter in "9h":
        key(letter)
    key("enter")
    key("esc")
    time.sleep(1)
    expect(changed(before, keep("lembrete", "reminder")) > 0.01, "the reminder was not created")
    key("ctrl", "1")
    key("ctrl", "e")
    time.sleep(1)
    keep("editar", "edit")
    key("ctrl", "e")
    time.sleep(0.6)
    x, y, right, _ = bounds(window(name))
    s = scale()
    click(right - 120 * s, y + 36 * s)
    time.sleep(1)
    gallery = keep("galeria", "gallery")
    for letter in "bateria":
        key(letter)
    time.sleep(1)
    found = keep("busca", "search")
    expect(changed(gallery, found) > 0.01, "the gallery's search changed nothing")
    # Enter adds what was found; the tabs are kept from here on, also on
    # the narrow panel.
    key("enter")
    key("esc")
    time.sleep(1)
    keep("adicionado", "added")
    command("widgets-hide", 0.6)
    settings_open()
    return "painel largo com cinco abas; desligado, painel estreito na lateral"


for part in ("enabled", "win_w"):

    def widgets(name="widgets." + part):
        got = {}
        for on in (False, True):
            choose(name, on)
            got[on], pic = win_w()
            if pic:
                look(name, str(on), pic)
        expect(got == {False: False, True: True}, f"Win+W opened the widgets: {got}")
        return "Win + W abre os widgets só com a opção ligada"

    # The panel in the other lunar look.
    CHECKS["widgets." + part] = (widgets, {"theme__look": "luar"} if part == "enabled" else {})


@check("widgets.on_desktop")
def widgets_desktop():
    got = {}
    for on in (True, False):
        choose("widgets.on_desktop", on)
        time.sleep(2)
        got[on] = visible(lunar("Widgets"))
        look("widgets.on_desktop", str(on), whole())
    expect(got == {True: True, False: False}, f"the widgets stay on the desktop: {got}")
    return "o painel fica na área de trabalho e sai ao desligar"


@check("widgets.fahrenheit")
def fahrenheit():
    command("widgets", 8)
    command("widgets-hide", 0.5)

    def see():
        shown, pic = win_w()
        expect(shown, "the widgets did not open")
        return pic

    try:
        return differ("widgets.fahrenheit", [True, False], see, 0.0001)
    except Failed:
        raise NotHere("a previsão do tempo não carregou na nuvem")


def item_in(h, name):
    """Where the list item called `name` is in the window `h`."""
    script = """
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$w = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]%d)
$c = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::ListItem)
foreach ($i in $w.FindAll('Descendants', $c)) {
  if ($i.Current.Name -like '%s*') { $r = $i.Current.BoundingRectangle; "$([int]($r.X + 30)) $([int]($r.Y + $r.Height / 2))"; break }
}
""" % (h, name)
    r = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True, timeout=60)
    print("item:", r.stdout.strip(), r.stderr.strip()[:300], flush=True)
    return tuple(int(n) for n in r.stdout.split()[:2]) or None


@check("converter.enabled")
def converter():
    folder = OUT / "converter"
    folder.mkdir(exist_ok=True)
    Image.new("RGB", (300, 200), "orange").save(folder / "foto.png")
    subprocess.Popen(["explorer.exe", str(folder.resolve())])
    h = wait(lambda: window("CabinetWClass"), 15)
    expect(h, "Explorer did not open")
    time.sleep(3)
    got = {}
    try:
        for on in (False, True):
            choose("converter.enabled", on)
            command("settings-hide", 0.5)
            u32.ShowWindow(h, 9)
            u32.MoveWindow(h, 100, 120, 900, 600, True)
            u32.SetForegroundWindow(h)
            time.sleep(1.5)
            place = item_in(h, "foto")
            expect(place, "the file was not found in Explorer")
            fx, fy = place
            move(fx, fy)
            time.sleep(0.3)
            u32.keybd_event(VK["ctrl"], 0, 0, 0)
            button(True)
            for i in range(20):
                move(fx + 6 * i, fy + 5 * i)
                time.sleep(0.05)
            got[on] = bool(wait(lambda: visible(lunar("Radial")), 2))
            time.sleep(0.6)
            look("converter.enabled", str(on), grab((100, 120, 1000, 860)))
            key("esc")
            button(False)
            u32.keybd_event(VK["ctrl"], 0, 2, 0)
            time.sleep(1)
            settings_open()
    finally:
        button(False)
        u32.keybd_event(VK["ctrl"], 0, 2, 0)
        u32.PostMessageW(h, 0x0010, 0, 0)
    expect(got == {False: False, True: True}, f"the ring opened while dragging with Ctrl: {got}")
    return "a roda de formatos abre ao arrastar com Ctrl só com a opção ligada"


# General
visual("shell.language", ["en", "pt-BR", "auto"], lambda: grab(bounds(window(lunar("Settings")))), 0.005)


@check("shell.start_with_windows")
def startup():
    def registered():
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run") as k:
            i, names = 0, []
            while True:
                try:
                    names.append(winreg.EnumValue(k, i)[0])
                    i += 1
                except OSError:
                    break
        tasks = subprocess.run(["schtasks", "/query", "/fo", "csv"], capture_output=True, text=True, errors="replace")
        return any("lunar" in n.lower() for n in names) or "Lunar" in tasks.stdout

    got = {}
    for on in (True, False):
        choose("shell.start_with_windows", on)
        time.sleep(2)
        got[on] = registered()
    expect(got == {True: True, False: False}, f"registered to start with Windows: {got}")
    return "o Lunar entra e sai da inicialização do Windows"


def taskbar_shown():
    """Lunar has a hidden window of the same class for the tray."""
    h = None
    while h := u32.FindWindowExW(None, h, "Shell_TrayWnd", None):
        if u32.IsWindowVisible(h):
            return True
    return False


@check("shell.hide_taskbar")
def taskbar():
    got = {}
    for on in (False, True):
        choose("shell.hide_taskbar", on)
        time.sleep(2.5)
        got[on] = taskbar_shown()
        look("shell.hide_taskbar", str(on), dock())
    expect(got == {False: True, True: False}, f"the Windows taskbar is visible: {got}")
    return "a barra do Windows some ligada e volta desligada"


@check("shell.game_mode")
def game():
    script = (
        "import tkinter as t; r=t.Tk(); r.overrideredirect(1);"
        "r.geometry(f'{r.winfo_screenwidth()}x{r.winfo_screenheight()}+0+0'); r.configure(bg='black');"
        "r.attributes('-topmost',1); r.after(300,r.focus_force); r.after(11000,r.destroy); r.mainloop()"
    )
    got = {}
    for on in (True, False):
        choose("shell.game_mode", on)
        mark = LogMark()
        p = subprocess.Popen([sys.executable, "-c", script])
        time.sleep(2)
        w, h = screen_size()
        click(w // 2, h // 2)
        got[on] = mark.saw("game mode on", 8)
        p.wait(20)
        time.sleep(3)
    expect(got[False] is False, "game mode came on with the option off")
    if not got[True]:
        raise NotHere("o Windows da nuvem não reconhece a janela de teste como jogo")
    return "com um app em tela cheia, o Lunar cede a CPU só com a opção ligada"


@check("shell.win_key")
def win_key():
    def tap():
        park()
        key("win")
        time.sleep(1.8)
        got = "none"
        if visible(lunar("Start")):
            got = "menu"
        elif visible(lunar("Launcher")):
            got = "launcher"
        else:
            buf = ctypes.create_unicode_buffer(200)
            u32.GetClassNameW(u32.GetForegroundWindow(), buf, 200)
            if "CoreWindow" in buf.value or "Search" in buf.value:
                got = "start"
        shot = whole()
        key("esc")
        command("start-hide", 0.3)
        command("launcher-hide", 0.5)
        return got, shot

    got = {}
    for v in ("launcher", "start", "none", "menu"):
        choose("shell.win_key", v)
        got[v], shot = tap()
        look("shell.win_key", v, shot)
        settings_open()
    wrong = {v: g for v, g in got.items() if v != g}
    expect(not wrong, f"what the key opened: {got}")
    return "a tecla Windows abre cada uma das quatro escolhas"


def front():
    buf = ctypes.create_unicode_buffer(200)
    u32.GetWindowTextW(u32.GetForegroundWindow(), buf, 200)
    return buf.value


def bring(title):
    # The settings window may cover its title bar: no click. An empty mouse
    # event lets this process choose the window in front.
    u32.mouse_event(1, 0, 0, 0, 0)
    u32.SwitchToThisWindow(u32.FindWindowW(None, title), True)
    expect(wait(lambda: front() == title, 4), f"{title} did not come to the front ({front()!r})")


@contextlib.contextmanager
def two_windows():
    """Two plain windows, lunar-one and lunar-two."""
    script = (
        "import sys, tkinter as t; r=t.Tk(); r.title(sys.argv[1]); r.configure(bg=sys.argv[2]);"
        "r.geometry(sys.argv[3]); r.after(300,r.focus_force); r.mainloop()"
    )
    apps = [
        subprocess.Popen([sys.executable, "-c", script, title, color, place])
        for title, color, place in (
            ("lunar-one", "#2BB673", "520x320+80+120"),
            ("lunar-two", "#4C8DFF", "620x300+700+420"),
        )
    ]
    try:
        for title in ("lunar-one", "lunar-two"):
            expect(wait(lambda t=title: u32.FindWindowW(None, t), 10), f"{title} did not open")
        time.sleep(1)
        yield
    finally:
        for p in apps:
            p.kill()


@check("shell.alt_tab")
def alt_tab():
    def switch(hold, *more):
        """Alt+Tab from one window; whether the switcher showed, and the
        window in front afterwards."""
        bring("lunar-one")
        bring("lunar-two")
        u32.keybd_event(0x12, 0, 0, 0)
        try:
            for code in (0x09, *more):
                u32.keybd_event(code, 0, 0, 0)
                u32.keybd_event(code, 0, 2, 0)
                time.sleep(0.05)
            time.sleep(hold)
            shown = visible(lunar("Switcher"))
            if hold > 0.5:
                look("shell.alt_tab", "Lunar" if shown else "Windows", whole())
        finally:
            u32.keybd_event(0x12, 0, 2, 0)
        time.sleep(1)
        expect(not visible(lunar("Switcher")), "the switcher stayed open")
        return shown, front()

    with two_windows():
        choose("shell.alt_tab", True)
        got = {
            "held": switch(1.2),
            "quick": switch(0.0),
            "Esc": switch(0.6, 0x1B),
        }
        choose("shell.alt_tab", False)
        got["off"] = switch(1.2)
        choose("shell.alt_tab", True)
    expect(got["held"] == (True, "lunar-one"), f"Alt+Tab, held: {got}")
    expect(got["quick"] == (False, "lunar-one"), f"a quick Alt+Tab: {got}")
    expect(got["Esc"] == (False, "lunar-two"), f"Esc stays: {got}")
    expect(got["off"][0] is False, f"with the option off: {got}")
    return "Alt+Tab abre o do Lunar e troca de janela; Esc desiste; desligado, fica o do Windows"


@check("shell.win_tab")
def win_tab():
    panel = lunar("Switcher")

    def view(label):
        key("win", "tab")
        shown = bool(wait(lambda: visible(panel), 3))
        time.sleep(1)
        look("shell.win_tab", label, whole())
        return shown

    def desktops():
        path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops"
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as k:
                return max(1, len(winreg.QueryValueEx(k, "VirtualDesktopIDs")[0]) // 16)
        except OSError:
            return 1

    def current():
        """The desktop in use: Windows 10 keeps it by session."""
        root = r"Software\Microsoft\Windows\CurrentVersion\Explorer"
        session = wintypes.DWORD()
        kernel = ctypes.windll.kernel32
        kernel.ProcessIdToSessionId(kernel.GetCurrentProcessId(), ctypes.byref(session))
        for path in (rf"{root}\VirtualDesktops", rf"{root}\SessionInfo\{session.value}\VirtualDesktops"):
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as k:
                    return winreg.QueryValueEx(k, "CurrentVirtualDesktop")[0]
            except OSError:
                pass
        return None

    def go(steps, label):
        """Goes to another desktop by its button; where that ends up."""
        view(label)
        key("up")
        for s in steps:
            key(s)
        key("enter")
        # Long enough to be sent back.
        time.sleep(2)
        return current()

    with two_windows():
        choose("shell.win_tab", True)
        bring("lunar-one")
        bring("lunar-two")
        expect(view("Lunar"), "Win+Tab did not open Lunar's task view")
        key("esc")
        time.sleep(1)
        expect(not visible(panel) and front() == "lunar-two", f"Esc: {front()!r} in front")
        view("again")
        key("right")
        key("enter")
        time.sleep(1)
        expect(not visible(panel) and front() == "lunar-one", f"the next window: {front()!r} in front")
        before = desktops()
        view("new desktop")
        key("up")
        key("left")
        time.sleep(0.3)
        look("shell.win_tab", "button chosen", whole())
        key("enter")
        made = wait(lambda: desktops() == before + 1, 5)
        time.sleep(1.5)
        second = current()
        # The first one has windows, one of which gets the focus.
        first = go(["left"], "second desktop")
        again = go(["right"], "back on the first")
        print("desktops:", first, second, again)
        # Closed from the first one, which stays in use.
        go(["left"], "second again")
        view("closing the second")
        key("up")
        key("right")
        key("delete")
        closed = wait(lambda: desktops() == before, 5)
        time.sleep(1.5)
        stayed = current()
        settings_open()
        choose("shell.win_tab", False)
        key("win", "tab")
        time.sleep(2.5)
        off = visible(panel)
        look("shell.win_tab", "Windows", whole())
        key("esc")
        time.sleep(1)
        settings_open()
        choose("shell.win_tab", True)
    expect(made, f"no new desktop: {before} before, {desktops()} now")
    expect(first != second and again == second, f"going between desktops: {second}, {first}, {again}")
    expect(closed, "the new desktop did not close")
    expect(stayed == first, f"closing the other desktop left {first} for {stayed}")
    expect(not off, "Lunar's task view opened with the option off")
    return "Win + Tab mostra as janelas e as áreas de trabalho, cria e fecha uma; desligado, fica o do Windows"


def frame(title):
    """The part of a window that shows (DWM's extended frame)."""
    h = u32.FindWindowW(None, title)
    r = wintypes.RECT()
    ctypes.windll.dwmapi.DwmGetWindowAttribute(h, 9, ctypes.byref(r), ctypes.sizeof(r))
    return r.left, r.top, r.right, r.bottom


@check("shell.snap")
def snapping():
    left, top, right, bottom = work_area()
    middle, center = (left + right) // 2, (top + bottom) // 2
    offer = lunar("Switcher")

    def size(title):
        f = frame(title)
        return f[2] - f[0], f[3] - f[1]

    def fills(title, want):
        ok = wait(lambda: all(abs(a - b) <= 2 for a, b in zip(frame(title), want)), 4)
        expect(ok, f"{title} is at {frame(title)}, not at {want}")

    def drag(title, to, label):
        """Drags a window by its title bar; whether Lunar's pane showed."""
        x, y, r, _ = frame(title)
        x, y = (x + r) // 2, y + 12
        move(x, y)
        time.sleep(0.2)
        button(True)
        for i in range(1, 21):
            move(x + (to[0] - x) * i // 20, y + (to[1] - y) * i // 20)
            time.sleep(0.03)
        time.sleep(0.6)
        pane = visible(lunar("Snap"))
        look("shell.snap", label, whole())
        button(False)
        time.sleep(1.2)
        return pane

    def windows_own():
        on = wintypes.BOOL()
        u32.SystemParametersInfoW(0x90, 0, ctypes.byref(on), 0)
        return bool(on.value)

    # Lunar follows Windows' "show what I can snap next to it", which the
    # runners' Windows may have off.
    advanced = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, advanced) as k:
        try:
            print("SnapAssist:", winreg.QueryValueEx(k, "SnapAssist"))
        except OSError:
            print("SnapAssist: not set")
        winreg.SetValueEx(k, "SnapAssist", 0, winreg.REG_DWORD, 1)

    with two_windows():
        choose("shell.snap", True)
        expect(not windows_own(), "Windows' own snapping stayed on")
        # The click on the settings brings their window forward once more.
        time.sleep(1)
        bring("lunar-two")
        time.sleep(0.5)
        bring("lunar-one")
        before = size("lunar-one")
        key("win", "left")
        fills("lunar-one", (left, top, middle, bottom))
        offered = wait(lambda: visible(offer), 3)
        time.sleep(0.8)
        look("shell.snap", "offer", whole())
        expect(offered, "no windows were offered for the other half")
        key("enter")
        fills("lunar-two", (middle, top, right, bottom))
        time.sleep(0.8)
        look("shell.snap", "halves", whole())
        bring("lunar-one")
        key("win", "up")
        fills("lunar-one", (left, top, middle, center))
        key("esc")
        time.sleep(0.5)
        pane = drag("lunar-one", (middle, center), "dragged away")
        expect(not pane, "the pane of glass showed in the middle of the screen")
        expect(size("lunar-one") == before, f"dragged away: {size('lunar-one')}, before {before}")
        expect(drag("lunar-one", (screen_size()[0] - 1, center), "right edge"), "no pane at the edge")
        fills("lunar-one", (middle, top, right, bottom))
        key("esc")
        time.sleep(0.5)
        drag("lunar-one", (middle, 0), "top edge")
        h = u32.FindWindowW(None, "lunar-one")
        expect(u32.IsZoomed(h), "the top edge did not maximize")
        key("win", "down")
        time.sleep(1)
        expect(not u32.IsZoomed(h) and size("lunar-one") == before, "Win+Down did not restore it")
        # The two windows cover the settings by now.
        bring("Lunar Settings")
        choose("shell.snap", False)
        expect(windows_own(), "Windows' own snapping did not come back")
        bring("lunar-one")
        key("win", "left")
        time.sleep(2)
        off = visible(offer)
        look("shell.snap", "Windows", whole())
        key("esc")
        bring("Lunar Settings")
        choose("shell.snap", True)
    expect(not off, "Lunar offered windows with the option off")
    return "arrastar até a borda e Win + setas encaixam; o Lunar oferece as outras janelas; desligado, fica o do Windows"


@check("shell.desktop_menu")
def desktop_menu():
    left, top, right, bottom = work_area()
    empty = (right - 120, top + 200)
    menu, native = lunar("Menu"), "#32768"

    def windows_menu(at):
        """Windows 11 draws its menu in a window of its own kind: whatever
        now covers the desktop beside the pointer."""
        if visible(native):
            return True
        for side in (-30, 30):
            h = u32.WindowFromPoint(wintypes.POINT(at[0] + side, at[1] + 40))
            name = ctypes.create_unicode_buffer(100)
            u32.GetClassNameW(u32.GetAncestor(h, 2), name, 100)
            if name.value not in ("Progman", "WorkerW"):
                return True
        return False

    def right_click(at):
        """Which menu a right click opens there."""
        move(*at)
        time.sleep(0.3)
        u32.mouse_event(0x08, 0, 0, 0, 0)
        u32.mouse_event(0x10, 0, 0, 0, 0)
        wait(lambda: visible(menu) or windows_menu(at), 4)
        time.sleep(0.8)
        return "Lunar" if visible(menu) else "Windows" if windows_menu(at) else "none"

    def choose_row(downs, inner):
        """Opens a page of the menu and picks one of its rows (after "back")."""
        # Off the menu, or the row under the pointer would be chosen.
        move(right - 200, bottom - 60)
        time.sleep(0.3)
        for _ in range(downs):
            key("down")
        key("enter")
        time.sleep(0.4)
        for _ in range(inner + 1):
            key("down")

    copy_text("lunar")
    desktop = Path(os.environ["USERPROFILE"]) / "Desktop"
    before = set(desktop.iterdir())
    choose("shell.desktop_menu", True)
    got = {"empty": right_click(empty)}
    look("shell.desktop_menu", "Lunar", whole())
    # View, Sort by, Refresh and, with no files copied, New.
    choose_row(4, 1)
    look("shell.desktop_menu", "New", whole())
    key("enter")
    made = wait(lambda: set(desktop.iterdir()) - before, 5)
    time.sleep(2)
    look("shell.desktop_menu", "new folder", whole())
    key("esc")
    for path in made or ():
        path.rmdir()
    right_click(empty)
    choose_row(1, 1)
    look("shell.desktop_menu", "View", whole())
    key("enter")
    time.sleep(2)
    look("shell.desktop_menu", "large icons", whole())
    right_click(empty)
    choose_row(1, 2)
    key("enter")
    time.sleep(1)
    right_click(empty)
    # While the first menu is open, outside of it.
    move(right - 100, bottom - 160)
    u32.mouse_event(0x08, 0, 0, 0, 0)
    u32.mouse_event(0x10, 0, 0, 0, 0)
    time.sleep(2)
    got["twice"] = "Lunar" if visible(menu) and bounds(window(menu))[3] > bottom - 200 else "none"
    look("shell.desktop_menu", "twice", whole())
    key("esc")
    got["icon"] = right_click((left + 38, top + 40))
    look("shell.desktop_menu", "on an icon", whole())
    key("esc")
    choose("shell.desktop_menu", False)
    got["off"] = right_click(empty)
    look("shell.desktop_menu", "Windows", whole())
    key("esc")
    settings_open()
    choose("shell.desktop_menu", True)
    expect(got == {"empty": "Lunar", "twice": "Lunar", "icon": "Windows", "off": "Windows"}, f"menus opened: {got}")
    expect(made, "New > Folder made no folder")
    return "o clique direito na área de trabalho abre o menu do Lunar; num ícone, e desligado, o do Windows"


@check("shell.win_r")
def win_r():
    panel = lunar("Launcher")

    def run(line):
        """Types a line in Lunar's run box; whether the box stayed open."""
        key("win", "r")
        expect(wait(lambda: visible(panel), 3), "Win+R did not open Lunar's run box")
        time.sleep(0.8)
        h = window(panel)
        for ch in line:
            u32.PostMessageW(h, 0x0102, ord(ch), 0)
            time.sleep(0.04)
        time.sleep(0.6)
        look("shell.win_r", line, whole())
        key("enter")
        time.sleep(2.5)
        return visible(panel)

    choose("shell.win_r", True)
    folder = OUT.resolve() / "run box"
    folder.mkdir(exist_ok=True)
    made = folder / "made.txt"
    stayed = run(f'cmd /c echo lunar> "{made}"')
    expect(made.exists() and not stayed, f"a command with arguments: made {made.exists()}, box open {stayed}")
    expect(run("lunar-does-not-exist"), "the box closed on a name Windows cannot open")
    look("shell.win_r", "not found", whole())
    command("launcher-hide", 0.5)
    history = Path(os.environ["LOCALAPPDATA"]) / "Lunar" / "run_history.toml"
    kept = history.read_text(encoding="utf-8")
    expect("made.txt" in kept and "does-not-exist" not in kept, f"commands remembered: {kept}")
    settings_open()
    choose("shell.win_r", False)
    key("win", "r")
    time.sleep(2)
    off = visible(panel)
    look("shell.win_r", "Windows", whole())
    key("esc")
    command("launcher-hide", 0.5)
    settings_open()
    choose("shell.win_r", True)
    expect(not off, "Lunar's run box opened with the option off")
    return "Win + R roda o que se digita, avisa quando não existe; desligado, fica o do Windows"


@check("shell.win_x")
def win_x():
    menu = lunar("Menu")
    got = {}

    def hide_leftover():
        """Without a real session, Windows' menu can miss both Esc and
        clicks, and then covers the settings for the checks that follow."""
        time.sleep(0.5)
        x, y, r, b = bounds(window(lunar("Settings")))
        name = ctypes.create_unicode_buffer(100)
        for at in ((x + 250, (y + b) // 2), (x + 250, b - 40)):
            h = u32.GetAncestor(u32.WindowFromPoint(wintypes.POINT(*at)), 2)
            u32.GetClassNameW(h, name, 100)
            shell, owner = wintypes.DWORD(), wintypes.DWORD()
            u32.GetWindowThreadProcessId(u32.GetShellWindow(), ctypes.byref(shell))
            u32.GetWindowThreadProcessId(h, ctypes.byref(owner))
            # The settings may have closed. What shows then can be the desktop
            # itself, and hiding that leaves nothing to right click.
            desktop = name.value in ("Progman", "WorkerW", "Shell_TrayWnd")
            if owner.value == shell.value and not desktop:
                print("Windows' menu stayed open:", name.value)
                u32.ShowWindowAsync(h, 0)
                time.sleep(0.3)

    for on in (False, True):
        choose("shell.win_x", on)
        park()
        key("win", "x")
        got[on] = bool(wait(lambda: visible(menu), 2.5))
        time.sleep(1)
        look("shell.win_x", "Lunar" if on else "Windows", whole())
        if on:
            # The first entry, Apps and Features, opens Windows' settings.
            key("down")
            time.sleep(0.3)
            key("enter")
            opened = wait(lambda: u32.FindWindowW("ApplicationFrameWindow", None), 12)
            time.sleep(1.5)
            look("shell.win_x", "first entry", whole())
            expect(not visible(menu), "the menu stayed open")
            subprocess.run(["taskkill", "/f", "/im", "SystemSettings.exe"], capture_output=True)
        else:
            key("esc")
            key("esc")
            hide_leftover()
        settings_open()
    expect(got == {False: False, True: True}, f"Win+X opened Lunar's menu: {got}")
    expect(opened, "Apps and Features did not open")
    return "Win + X abre o menu do Lunar e a escolha funciona; desligado, fica o do Windows"


@check("shell.display")
def display():
    press("shell.display", "step", "+")
    expect(wait(lambda: value_of(config(), "shell.display") == 1, 3), "+ did not reach config.toml")
    time.sleep(1.5)
    expect(visible(lunar("Dock")), "the dock is gone with a monitor that does not exist")
    raise NotHere("precisa de dois monitores; com um só, a dock continua no lugar")


# ---------------------------------------------------------------- the run


def sheet(name):
    shots = SHOTS.get(name)
    if not shots:
        return
    width = 620
    rows = []
    for label, pic in shots[:9]:
        k = min(1.0, width / pic.size[0], 420 / pic.size[1])
        rows.append((label, pic.resize((max(1, int(pic.size[0] * k)), max(1, int(pic.size[1] * k))))))
    cols = 2 if len(rows) > 1 else 1
    lines = [rows[i : i + cols] for i in range(0, len(rows), cols)]
    height = sum(max(p.size[1] for _, p in line) + 24 for line in lines)
    out = Image.new("RGB", (cols * (width + 10), height), (28, 30, 36))
    draw, y = ImageDraw.Draw(out), 0
    for line in lines:
        for i, (label, pic) in enumerate(line):
            draw.text((i * (width + 10) + 4, y + 5), label, fill="white")
            out.paste(pic, (i * (width + 10), y + 20))
        y += max(p.size[1] for _, p in line) + 24
    out.save(OUT / f"{name}.jpg", quality=80)


def learn_layout():
    """Opens every section, notes where each option is and pictures it."""
    settings_open()
    s = scale()
    i = 0
    while True:
        x, y, r, b = bounds(window(lunar("Settings")))
        top = y + (SECTION_TOP + i * SECTION_H + 17) * s
        if top > b:
            break
        click(x + (SIDE / 2) * s, top)
        if not wait(lambda: read_map()[0][0] == i, 1.5):
            break
        time.sleep(0.5)
        for name, *_ in read_map()[1]:
            LAYOUT.setdefault(name, i)
        for page in range(6):
            park()
            time.sleep(0.4)
            grab((x, y, r, b)).save(OUT / f"section-{i}-{page}.jpg", quality=88)
            before = read_map()[0][3]
            u32.keybd_event(0x22, 0, 0, 0)
            u32.keybd_event(0x22, 0, 2, 0)
            if not wait(lambda: read_map()[0][3] != before, 0.8):
                break
        i += 1
    # Typing searches.
    h = window(lunar("Settings"))
    for ch in "relogio":
        u32.PostMessageW(h, 0x0102, ord(ch), 0)
    time.sleep(0.8)
    grab(bounds(h)).save(OUT / "section-search.jpg", quality=88)
    found = {h[0] for h in read_map()[1]}
    expect(i > 5, f"only {i} sections opened")
    expect("topbar.show_seconds" in found, f"searching found {found}")
    key("esc")


def scenes():
    """Lunar in each look and Start menu, for the pictures of the options."""
    command("settings-hide", 0.5)
    subprocess.run(["taskkill", "/f", "/im", "notepad.exe"], capture_output=True)
    looks = {"classic": "aurora", "luar": "moon", "eclipse": "eclipse"}
    for style, wall in looks.items():
        more = {"theme__accent": "#FF6B4A"} if style == "eclipse" else {}
        prepare(theme__look=style, start__style="phases", wallpaper__enabled=True, wallpaper__style=wall, **more)
        time.sleep(4)
        for panel in ("start", "controls", "widgets", "launcher"):
            command(panel, 2.5)
            grab().save(OUT / f"scene-{style}-{panel}.jpg", quality=90)
            command(panel + "-hide", 1)
    for menu in ("orbit", "bismuth"):
        prepare(start__style=menu, wallpaper__enabled=True, wallpaper__style="aurora")
        time.sleep(2)
        command("start", 2.5)
        grab().save(OUT / f"scene-start-{menu}.jpg", quality=90)
        command("start-hide", 1)
    prepare(wallpaper__enabled=True, wallpaper__style="gradient")
    time.sleep(4)
    grab().save(OUT / "scene-gradient.jpg", quality=90)


def dismiss_dialogs():
    """Messages of the runner itself, such as the one about its page file."""
    for title in ("Performance Options", "System Properties") * 3:
        if h := u32.FindWindowW("#32770", title):
            u32.PostMessageW(h, 0x0010, 0, 0)
            time.sleep(0.5)


def resolution(w, h):
    class DevMode(ctypes.Structure):
        _fields_ = [
            ("name", ctypes.c_wchar * 32), ("spec", wintypes.WORD), ("driver", wintypes.WORD),
            ("size", wintypes.WORD), ("extra", wintypes.WORD), ("fields", wintypes.DWORD), ("pos", ctypes.c_long * 2),
            ("orient", wintypes.DWORD), ("fixed", wintypes.DWORD), ("a", ctypes.c_short * 5),
            ("form", ctypes.c_wchar * 32), ("log", wintypes.WORD), ("bits", wintypes.DWORD),
            ("w", wintypes.DWORD), ("h", wintypes.DWORD), ("rest", wintypes.DWORD * 10),
        ]

    m = DevMode()
    m.size = ctypes.sizeof(DevMode)
    m.w, m.h, m.fields = w, h, 0x80000 | 0x100000
    code = u32.ChangeDisplaySettingsW(ctypes.byref(m), 0)
    time.sleep(2)
    print(f"screen {screen_size()} (asked for {w}x{h}: {code})")


def main():
    global OUT
    args = argparse.ArgumentParser()
    args.add_argument("--exe", required=True)
    args.add_argument("--out", default="out")
    args.add_argument("--only", default="")
    args = args.parse_args()
    OUT = Path(args.out)
    OUT.mkdir(parents=True, exist_ok=True)
    LOGS.mkdir(parents=True, exist_ok=True)
    CONFIG.parent.mkdir(parents=True, exist_ok=True)
    resolution(1920, 1080)
    CONFIG.write_text(tomli_w.dumps({"shell": {"language": "pt-BR"}}), "utf-8")
    ctypes.windll.shell32.ShellExecuteW(None, "open", "powershell", "-c (New-Object -ComObject Shell.Application).MinimizeAll()", None, 0)
    time.sleep(3)
    no_location_prompt()
    WIDGETS.write_text(tomli_w.dumps(MY_WIDGETS), "utf-8")
    exe = Path(args.exe).resolve()
    start_app(exe)
    dismiss_dialogs()
    learn_layout()
    untested = sorted(set(LAYOUT) - set(CHECKS))
    names = [n for n in LAYOUT if n in CHECKS]
    if args.only:
        names = [n for n in names if any(n.startswith(p) for p in args.only.split(","))]
    for name in names:
        run, prep = CHECKS[name]
        began = time.time()
        for attempt in (1, 2):
            SHOTS.pop(name, None)
            try:
                if PROC.poll() is not None:
                    start_app(exe)
                    raise Failed("Lunar had closed")
                prepare(**prep)
                settings_open()
                detail, status = run(), "ok"
                settings_open()
                restore(name)
            except NotHere as e:
                detail, status = str(e), "pc"
            except Exception as e:  # noqa: BLE001 - every failure goes in the table
                if not isinstance(e, Failed):
                    traceback.print_exc()
                detail, status = f"{type(e).__name__}: {e}", "failed"
            if status != "failed":
                break
            if attempt == 1:
                print(f"{name}: first attempt: {detail}", flush=True)
        for shots in [n for n in SHOTS if n == name or n.startswith(name + "-")]:
            sheet(shots)
        RESULTS[name] = {"status": status, "detail": detail, "attempts": attempt}
        print(f"{status:7} {name:34} {detail} [{time.time() - began:.0f} s]", flush=True)
        (OUT / "results.json").write_text(json.dumps(RESULTS, indent=1, ensure_ascii=False), "utf-8")
    if args.only.startswith("theme."):
        scenes()
    alive = PROC.poll() is None
    command("finish", 3)
    text = log_text()
    panics = re.findall(r".*(?:panic|fatal error).*", text)
    failed = [n for n, r in RESULTS.items() if r["status"] == "failed"]
    lines = ["| Option | Result | Detail |", "|---|---|---|"]
    lines += [f"| `{n}` | {r['status']} | {r['detail']} |" for n, r in RESULTS.items()]
    (OUT / "results.md").write_text("\n".join(lines) + "\n", "utf-8")
    print(f"{len(RESULTS)} options: {len(failed)} failed, untested {untested}, alive {alive}, panics {panics}")
    sys.exit(1 if failed or untested or panics or not alive else 0)


if __name__ == "__main__":
    main()
