"""Locks a real Windows desktop with and without Lunar, and reports what is in
front and whether a key and a click still dismiss the lock screen's picture."""

import argparse
import ctypes
import json
import os
import platform
import subprocess
import time
from ctypes import wintypes
from pathlib import Path

from PIL import ImageGrab

u32 = ctypes.WinDLL("user32", use_last_error=True)
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
wts = ctypes.WinDLL("wtsapi32", use_last_error=True)
u32.SetProcessDPIAware()
u32.OpenInputDesktop.restype = wintypes.HANDLE
u32.GetForegroundWindow.restype = wintypes.HWND
u32.CloseDesktop.argtypes = [wintypes.HANDLE]
u32.GetUserObjectInformationW.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
u32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.c_void_p]
u32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
u32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.c_void_p]
u32.IsWindowVisible.argtypes = [wintypes.HWND]
k32.OpenProcess.restype = wintypes.HANDLE
k32.CloseHandle.argtypes = [wintypes.HANDLE]
k32.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.c_void_p]
T0 = time.time()


def say(*a):
    print(f"[{time.time() - T0:6.2f}]", *a, flush=True)


def input_desktop():
    d = u32.OpenInputDesktop(0, False, 1)
    if not d:
        return f"denied({ctypes.get_last_error()})"
    name = ctypes.create_unicode_buffer(64)
    u32.GetUserObjectInformationW(d, 2, name, 128, None)
    u32.CloseDesktop(d)
    return name.value


def owner(h):
    pid = wintypes.DWORD()
    u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
    p = k32.OpenProcess(0x1000, False, pid.value)
    if not p:
        return f"pid {pid.value}"
    n = wintypes.DWORD(512)
    b = ctypes.create_unicode_buffer(512)
    k32.QueryFullProcessImageNameW(p, 0, b, ctypes.byref(n))
    k32.CloseHandle(p)
    return b.value.rsplit("\\", 1)[-1]


def describe(h):
    if not h:
        return "none"
    c = ctypes.create_unicode_buffer(128)
    u32.GetClassNameW(h, c, 128)
    r = wintypes.RECT()
    u32.GetWindowRect(h, ctypes.byref(r))
    band = wintypes.DWORD()
    try:
        u32.GetWindowBand(wintypes.HWND(h), ctypes.byref(band))
    except AttributeError:
        pass
    return f"{owner(h)}/{c.value} band {band.value} {r.left},{r.top},{r.right},{r.bottom}"


def session_flag():
    """0 locked, 1 unlocked."""
    p = ctypes.c_void_p()
    n = wintypes.DWORD()
    if not wts.WTSQuerySessionInformationW(None, wintypes.DWORD(0xFFFFFFFF), 25, ctypes.byref(p), ctypes.byref(n)):
        return None
    flags = ctypes.cast(p, ctypes.POINTER(ctypes.c_int32))[4]
    wts.WTSFreeMemory(p)
    return flags


def state():
    return input_desktop(), describe(u32.GetForegroundWindow()), session_flag()


def watch(seconds, until=None):
    last, end = None, time.time() + seconds
    while time.time() < end:
        s = state()
        if s != last:
            say("desktop", s[0], "| front", s[1], "| session flag", s[2])
            last = s
        if until and until(s):
            return True
        time.sleep(0.05)
    return False


def shot(name):
    try:
        ImageGrab.grab().convert("RGB").resize((960, 600)).save(OUT / f"{name}.jpg", quality=70)
    except OSError as e:
        say("no picture:", name, e)


def tap(*codes):
    for c in codes:
        u32.keybd_event(c, 0, 0, 0)
        time.sleep(0.04)
    for c in reversed(codes):
        u32.keybd_event(c, 0, 2, 0)
        time.sleep(0.04)


def click():
    w, h = u32.GetSystemMetrics(0), u32.GetSystemMetrics(1)
    u32.SetCursorPos(w // 2, h // 2)
    u32.mouse_event(2, 0, 0, 0, 0)
    time.sleep(0.06)
    u32.mouse_event(4, 0, 0, 0, 0)


a = argparse.ArgumentParser()
a.add_argument("--exe")
a.add_argument("--case", default="none")
a.add_argument("--dismiss", default="key")
a = a.parse_args()
OUT = Path("settings-check")
OUT.mkdir(exist_ok=True)
say("Windows", platform.version(), platform.machine(), "case", a.case, "dismiss", a.dismiss)
subprocess.run(["query", "session"])
if a.case != "none":
    cfg = Path(os.environ["APPDATA"]) / "Lunar" / "config.toml"
    cfg.parent.mkdir(parents=True, exist_ok=True)
    text = '[shell]\nlanguage = "pt-BR"\n[theme]\nlook = "eclipse"\n'
    if a.case in ("full", "picture"):
        text += '[lockscreen]\npicture = "match"\n'
    if a.case == "full":
        text += '[screensaver]\nenabled = true\nminutes = 5\nlock = true\n'
    cfg.write_text(text)
    p = subprocess.Popen([a.exe])
    time.sleep(25)
    say("Lunar runs:", p.poll() is None)
    if a.case == "picture":
        p.kill()
        time.sleep(2)
W = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon"
P = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Personalization"
subprocess.run(["reg", "query", P])
subprocess.run(["reg", "query", W, "/v", "AutoAdminLogon"])
subprocess.run(["reg", "query", W, "/v", "ForceAutoLogon"])
for name in ("AutoAdminLogon", "ForceAutoLogon"):
    subprocess.run(["reg", "add", W, "/v", name, "/t", "REG_SZ", "/d", "0", "/f"])
subprocess.run(["reg", "delete", P, "/v", "NoLockScreen", "/f"])
say("before", *state())
shot("a-before")
say("Win+L")
tap(0x5B, 0x4C)
if not watch(4, lambda s: s[2] == 0 or s[0] != "Default"):
    say("Win+L was not taken from injected keys; LockWorkStation:", u32.LockWorkStation())
watch(6)
shot("b-locked")
subprocess.run(["tasklist", "/fi", "imagename eq LockApp.exe"])
subprocess.run(["tasklist", "/fi", "imagename eq LogonUI.exe"])
for i in range(3):
    if input_desktop() != "Default":
        break
    say("dismiss with", a.dismiss, i + 1)
    tap(0x20) if a.dismiss == "key" else click()
    watch(5, lambda s: s[0] != "Default")
shot("c-dismissed")
say("RESULT", json.dumps({"case": a.case, "dismiss": a.dismiss, "end": state()}))
