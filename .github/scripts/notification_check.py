"""Clicks notifications on Lunar's island with the real mouse, on a real
Windows desktop, and checks that each app answers as it does to Windows' own
banner.

Browsers: a page in a background tab sends a notification, as a chat does.
The click must reach the page and bring its tab forward, with no new window.
An app without a callback: its open window must come forward, with no second
one.

    python notification_check.py --exe lunar-ui.exe --out out
"""

import argparse
import contextlib
import ctypes
import http.server
import json
import os
import shutil
import sqlite3
import subprocess
import tempfile
import threading
import time
import traceback
import winreg
from ctypes import wintypes
from pathlib import Path

import settings_check as sc

PORT = 8765
SITE = f"http://localhost:{PORT}"
PROGRAMS = [Path(os.environ[v]) for v in ("ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA")]
BROWSERS = {
    "Chrome": ("Google/Chrome/Application/chrome.exe", r"SOFTWARE\Policies\Google\Chrome"),
    "Edge": ("Microsoft/Edge/Application/msedge.exe", r"SOFTWARE\Policies\Microsoft\Edge"),
    "Brave": ("BraveSoftware/Brave-Browser/Application/brave.exe", r"SOFTWARE\Policies\BraveSoftware\Brave"),
}
PAGE = """<!doctype html><title>Chat</title><script>
setTimeout(() => {
  const n = new Notification("Ana", { body: "Mensagem de teste", requireInteraction: true });
  n.onshow = () => fetch("/shown");
  n.onclick = () => { window.focus(); document.title = "Conversa aberta"; fetch("/clicked"); };
  n.onclose = () => fetch("/closed");
}, 9000);
</script>"""
SEEN = []


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        SEEN.append(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(PAGE.encode() if self.path == "/" else b"ok")

    def log_message(self, *_):
        pass


def titles(cls):
    """Titles of the visible windows of a class."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        name, text = ctypes.create_unicode_buffer(128), ctypes.create_unicode_buffer(256)
        sc.u32.GetClassNameW(h, name, 128)
        if name.value == cls and sc.u32.IsWindowVisible(h):
            sc.u32.GetWindowTextW(h, text, 256)
            if text.value:
                found.append(text.value)
        return True

    sc.u32.EnumWindows(each, 0)
    return found


def foreground():
    text = ctypes.create_unicode_buffer(256)
    sc.u32.GetWindowTextW(sc.u32.GetForegroundWindow(), text, 256)
    return text.value


def kept():
    """Windows' own list, to tell a Lunar fault from a missing notification."""
    db = Path(os.environ["LOCALAPPDATA"]) / "Microsoft/Windows/Notifications/wpndatabase.db"
    with contextlib.closing(sqlite3.connect(f"file:{db.as_posix()}?mode=ro", uri=True)) as c:
        return c.execute(
            "SELECT n.Id, h.PrimaryId, n.Type, CAST(n.Payload AS TEXT) FROM Notification n"
            " JOIN NotificationHandler h ON h.RecordId = n.HandlerId"
        ).fetchall()


def click_island(name):
    left, top, right, _ = sc.bounds(sc.window(sc.lunar("Island")))
    sc.grab().save(sc.OUT / f"{name}-1-antes.jpg", quality=80)
    sc.click((left + right) // 2, top + 34)


def browser(name):
    path, policy = BROWSERS[name]
    exe = next((p / path for p in PROGRAMS if (p / path).exists()), None)
    if not exe:
        return "não instalado aqui"
    with winreg.CreateKey(winreg.HKEY_LOCAL_MACHINE, policy) as k:
        winreg.SetValueEx(k, "DefaultNotificationsSetting", 0, winreg.REG_DWORD, 1)
    subprocess.run(["taskkill", "/f", "/im", exe.name], capture_output=True)
    SEEN.clear()
    profile = tempfile.mkdtemp()
    # The last address is the tab in front.
    subprocess.Popen(
        [exe, f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check", SITE, "about:blank"]
    )
    try:
        mark = sc.LogMark()
        sc.expect(sc.wait(lambda: "/shown" in SEEN, 40), f"the page sent no notification ({SEEN})")
        time.sleep(3.5)
        before = titles("Chrome_WidgetWin_1")
        print(name, "notifications kept:", json.dumps(kept(), ensure_ascii=False)[:3000], flush=True)
        click_island(name)
        answered = sc.wait(lambda: "/clicked" in SEEN, 12)
        time.sleep(1.5)
        sc.grab().save(sc.OUT / f"{name}-2-depois.jpg", quality=80)
        after, front = titles("Chrome_WidgetWin_1"), foreground()
        print(name, "windows:", before, "->", after, "| front:", front, "| page:", SEEN, flush=True)
        print(mark.new(), flush=True)
        sc.expect(answered, "the click did not reach the page")
        sc.expect(len(after) == len(before), f"another window opened: {before} -> {after}")
        sc.expect("Conversa aberta" in front, f"the tab is not in front: {front!r}")
        sc.expect(sc.wait(lambda: not any("Mensagem de teste" in str(r[3]) for r in kept()), 8), "it was not removed")
        return "o clique chegou à página e a aba dela veio para a frente, sem janela nova"
    finally:
        subprocess.run(["taskkill", "/f", "/im", exe.name], capture_output=True)
        time.sleep(1)
        shutil.rmtree(profile, ignore_errors=True)


def no_callback():
    """PowerShell sends notifications but registers no callback."""
    shell = subprocess.Popen(
        ["conhost.exe", "powershell", "-NoProfile", "-NoExit", "-Command", "$host.UI.RawUI.WindowTitle='Janela do teste'"]
    )
    try:
        sc.expect(sc.wait(lambda: titles("ConsoleWindowClass"), 15), "PowerShell did not open")
        time.sleep(2)
        sc.u32.ShowWindow(sc.window("ConsoleWindowClass"), 6)
        mark = sc.LogMark()
        sc.toast()
        time.sleep(3.5)
        before = titles("ConsoleWindowClass")
        click_island("PowerShell")
        came = sc.wait(lambda: "Janela do teste" in foreground(), 8)
        time.sleep(1.5)
        sc.grab().save(sc.OUT / "PowerShell-2-depois.jpg", quality=80)
        after = titles("ConsoleWindowClass")
        print("PowerShell windows:", before, "->", after, "| front:", foreground(), flush=True)
        print(mark.new(), flush=True)
        sc.expect(came, "its window did not come forward")
        sc.expect(len(after) == len(before), f"another window opened: {before} -> {after}")
        return "a janela aberta veio para a frente, sem abrir outra"
    finally:
        shell.kill()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", required=True)
    ap.add_argument("--out", default="notification-check")
    args = ap.parse_args()
    sc.OUT = Path(args.out)
    sc.OUT.mkdir(parents=True, exist_ok=True)
    threading.Thread(target=http.server.ThreadingHTTPServer(("", PORT), Site).serve_forever, daemon=True).start()
    sc.no_location_prompt()
    sc.start_app(args.exe)
    results = {}
    try:
        sc.expect(
            sc.wait(lambda: "notification access granted" in sc.log_text(), 20), "no access to notifications here"
        )
        for name, check in [(b, lambda b=b: browser(b)) for b in BROWSERS] + [("PowerShell", no_callback)]:
            try:
                results[name] = (True, check())
            except Exception as e:
                traceback.print_exc()
                results[name] = (False, str(e))
    except sc.Failed as e:
        results["Lunar"] = (False, str(e))
    finally:
        sc.PROC.kill()
    lines = ["| App | Resultado | O que aconteceu |", "|---|---|---|"]
    lines += [f"| {n} | {'ok' if ok else 'FALHOU'} | {why} |" for n, (ok, why) in results.items()]
    (sc.OUT / "results.md").write_text("\n".join(lines) + "\n", "utf-8")
    raise SystemExit(not all(ok for ok, _ in results.values()))


if __name__ == "__main__":
    main()
