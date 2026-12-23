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
import sqlite3
import subprocess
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
    "Chrome": ("Google/Chrome/Application/chrome.exe", r"SOFTWARE\Policies\Google\Chrome", "chrome"),
    "Edge": ("Microsoft/Edge/Application/msedge.exe", r"SOFTWARE\Policies\Microsoft\Edge", "edge"),
    "Brave": ("BraveSoftware/Brave-Browser/Application/brave.exe", r"SOFTWARE\Policies\BraveSoftware\Brave", "brave"),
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
ISLAND = True
CLICKER = None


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


def allow_access():
    """What the person's "yes" to Windows' question writes."""
    path = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener"
    for root in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        for sub in (path, path + r"\NonPackaged"):
            try:
                with winreg.CreateKey(root, sub) as k:
                    winreg.SetValueEx(k, "Value", 0, winreg.REG_SZ, "Allow")
            except OSError as e:
                print(f"notification access stays as it is: {e}")


def no_questions():
    """Windows' question about the location covers the whole screen."""
    for attempt in range(4):
        h = sc.u32.GetForegroundWindow()
        if "location" not in foreground():
            return
        if attempt < 2:
            sc.key("esc")
        else:
            pid = wintypes.DWORD()
            sc.u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
            out = subprocess.run(["taskkill", "/f", "/pid", str(pid.value)], capture_output=True, text=True)
            print("closed the location question:", out.stdout, out.stderr, flush=True)
        time.sleep(1.5)


def click(name, text):
    """The mouse on the island; without access to notifications, the same
    code without the island."""
    if ISLAND:
        return click_island(name)
    found = [r for r in kept() if text in str(r[3])]
    sc.expect(found, "Windows does not keep the notification")
    run = subprocess.run([str(CLICKER), str(found[-1][0]), found[-1][1]], capture_output=True, text=True, timeout=60)
    print(name, "answer:", run.stdout, run.stderr, flush=True)


def click_island(name):
    left, top, right, _ = sc.bounds(sc.window(sc.lunar("Island")))
    sc.grab().save(sc.OUT / f"{name}-1-antes.jpg", quality=80)
    sc.click((left + right) // 2, top + 34)


def browser(name):
    path, policy, app_id = BROWSERS[name]
    exe = next((p / path for p in PROGRAMS if (p / path).exists()), None)
    if not exe:
        return "não instalado aqui"
    with winreg.CreateKey(winreg.HKEY_LOCAL_MACHINE, policy) as k:
        winreg.SetValueEx(k, "DefaultNotificationsSetting", 0, winreg.REG_DWORD, 1)
    subprocess.run(["taskkill", "/f", "/im", exe.name], capture_output=True)
    SEEN.clear()
    # In the browser's own profile: a click goes to the browser as installed,
    # not to one started with another data folder. The last address is the
    # tab in front.
    start = time.time()
    subprocess.Popen([exe, "--no-first-run", "--no-default-browser-check", SITE, "about:blank"])
    try:
        mark = sc.LogMark()
        while time.time() < start + 7:
            no_questions()
            time.sleep(0.5)
        sc.expect(sc.wait(lambda: "/shown" in SEEN, 40), f"the page sent no notification ({SEEN})")
        time.sleep(3.5)
        before = titles("Chrome_WidgetWin_1")
        print(name, "notifications kept:", json.dumps(kept(), ensure_ascii=False)[:3000], flush=True)
        if not any(app_id in r[1].lower() and "Mensagem de teste" in str(r[3]) for r in kept()):
            return "este navegador não passou a notificação ao Windows nesta máquina; não testado"
        click(name, "Mensagem de teste")
        answered = sc.wait(lambda: "/clicked" in SEEN, 12)
        # Windows 11's own banner can hold the front for a moment.
        sc.wait(lambda: "Conversa aberta" in foreground(), 10)
        time.sleep(0.5)
        sc.grab().save(sc.OUT / f"{name}-2-depois.jpg", quality=80)
        after, front = titles("Chrome_WidgetWin_1"), foreground()
        print(name, "windows:", before, "->", after, "| front:", front, "| page:", SEEN, flush=True)
        print(mark.new(), flush=True)
        sc.expect(answered, "the click did not reach the page")
        sc.expect(len(after) == len(before), f"another window opened: {before} -> {after}")
        sc.expect("Conversa aberta" in front, f"the tab is not in front: {front!r}")
        gone = sc.wait(
            lambda: not any(app_id in r[1].lower() and "Mensagem de teste" in str(r[3]) for r in kept()), 8
        )
        sc.expect(gone or not ISLAND, "it was not removed")
        return "o clique chegou à página e a aba dela veio para a frente, sem janela nova"
    finally:
        subprocess.run(["taskkill", "/f", "/im", exe.name], capture_output=True)
        time.sleep(1)


def address():
    """A notification that leads to an address, as Windows' own do."""
    script = r"""
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType=WindowsRuntime] | Out-Null
$x = New-Object Windows.Data.Xml.Dom.XmlDocument
$x.LoadXml('<toast launch="ms-settings:about" activationType="protocol"><visual><binding template="ToastGeneric"><text>Teste de endereço</text></binding></visual></toast>')
$app = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($x))
"""
    no_questions()
    mark = sc.LogMark()
    subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, timeout=60)
    time.sleep(3.5)
    click("Endereço", "ms-settings:about")
    came = sc.wait(lambda: "Settings" in foreground(), 12)
    print("address front:", foreground(), mark.new(), flush=True)
    # Windows can take seconds to say it opened the page.
    answered = mark.saw("through its address", 15)
    subprocess.run(["taskkill", "/f", "/im", "SystemSettings.exe"], capture_output=True)
    sc.expect(came, "the page did not open")
    sc.expect(answered, "the page opened some other way")
    return "abriu a página das Configurações que a notificação indica"


def no_callback():
    """PowerShell sends notifications but registers no callback."""
    shell = subprocess.Popen(
        ["conhost.exe", "powershell", "-NoProfile", "-NoExit", "-Command", "$host.UI.RawUI.WindowTitle='Janela do teste'"]
    )
    try:
        sc.expect(sc.wait(lambda: titles("ConsoleWindowClass"), 15), "PowerShell did not open")
        no_questions()
        time.sleep(2)
        sc.u32.ShowWindow(sc.window("ConsoleWindowClass"), 6)
        mark = sc.LogMark()
        sc.toast()
        time.sleep(3.5)
        before = titles("ConsoleWindowClass")
        click("PowerShell", "Teste do Lunar")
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
    ap.add_argument("--clicker", type=Path, help="examples/click_notification.exe")
    args = ap.parse_args()
    global ISLAND, CLICKER
    CLICKER = args.clicker
    sc.OUT = Path(args.out)
    sc.OUT.mkdir(parents=True, exist_ok=True)
    threading.Thread(target=http.server.ThreadingHTTPServer(("", PORT), Site).serve_forever, daemon=True).start()
    sc.no_location_prompt()
    allow_access()
    sc.start_app(args.exe)
    results = {}
    try:
        ISLAND = bool(sc.wait(lambda: "notification access granted" in sc.log_text(), 15))
        print("clicks on the island:", ISLAND, flush=True)
        for name, check in [(b, lambda b=b: browser(b)) for b in BROWSERS] + [
            ("Endereço", address),
            ("PowerShell", no_callback),
        ]:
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
