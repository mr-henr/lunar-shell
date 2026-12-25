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
a.add_argument("--after", type=float)
a.add_argument("--nolock", type=int, default=0)
a.add_argument("--how", default="saver")
a.add_argument("--lock")
a = a.parse_args()
import threading, winreg
W = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon"
P = r"SOFTWARE\Policies\Microsoft\Windows\Personalization"
for name in ("AutoAdminLogon", "ForceAutoLogon"):
    subprocess.run(["reg", "add", W, "/v", name, "/t", "REG_SZ", "/d", "0", "/f"], capture_output=True)
if a.nolock:
    with winreg.CreateKey(winreg.HKEY_LOCAL_MACHINE, P) as k:
        winreg.SetValueEx(k, "NoLockScreen", 0, winreg.REG_DWORD, 1)
exe = str(Path(a.exe).resolve())
if a.how == "missing":
    exe = r"C:\nowhere\lunar-ui.exe"
if a.how == "other":
    exe = r"C:\Windows\System32\scrnsave.scr"
with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Control Panel\Desktop") as k:
    for n, v in (("SCRNSAVE.EXE", exe), ("ScreenSaveActive", "1"), ("ScreenSaverIsSecure", "1"), ("ScreenSaveTimeOut", "600")):
        winreg.SetValueEx(k, n, 0, winreg.REG_SZ, v)
for action, v in ((0x0F, 600), (0x77, 1), (0x11, 1)):
    u32.SystemParametersInfoW(action, v, None, 3)
u32.FindWindowW.restype = wintypes.HWND
u32.SetThreadDesktop.argtypes = [wintypes.HANDLE]
u32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
u32.GetShellWindow.restype = wintypes.HWND


def running(name):
    r = subprocess.run(["tasklist", "/fi", f"imagename eq {name}"], capture_output=True, text=True).stdout
    return name.lower() in r.lower()


say("before", state(), "after", a.after, "nolock", a.nolock)
p = subprocess.Popen([a.lock])
if a.how == "saver":
    start = time.time()
    while time.time() - start < 8 and not running("lunar-ui.exe"):
        time.sleep(0.05)
    say("saver process", running("lunar-ui.exe"))
    start = time.time()
    desk = u32.OpenInputDesktop(0, False, 0x10000000)
    say("saver on", state(), "open", bool(desk), ctypes.get_last_error())
    while time.time() - start < a.after:
        time.sleep(0.05)
    say("just before the key", state())
    
    
    def press():
        say("on its desktop", u32.SetThreadDesktop(desk), "window", describe(u32.GetForegroundWindow()))
        tap(0x1B)
    
    
    if desk:
        t = threading.Thread(target=press)
        t.start()
        t.join()
watch(7)
ok = state()[2] == 0 and state()[0].startswith("denied")
say("RESULT", "locked" if ok else "NOT LOCKED", json.dumps({"after": a.after, "nolock": a.nolock, "end": state(), "saver": running("lunar-ui.exe"), "LockApp": running("LockApp.exe"), "LogonUI": running("LogonUI.exe")}))
raise SystemExit(not ok)
