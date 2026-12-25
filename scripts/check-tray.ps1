<#
.SYNOPSIS
    Says why the top bar's tray could be empty on this PC.
.DESCRIPTION
    Repeats, step by step, what Lunar does to read Explorer's tray, and lists
    every window that answers to the tray's class from front to back. Nothing
    is changed: the only thing it touches is a small buffer it allocates in
    Explorer, as Lunar does, and frees at once. Run it as the signed-in user,
    not as administrator, while the tray is empty.
.EXAMPLE
    powershell -ExecutionPolicy Bypass -File check-tray.ps1
#>
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class TrayCheck {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32", SetLastError = true)] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32")] static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("user32")] static extern bool GetWindowBand(IntPtr h, out uint band);
    [DllImport("user32", SetLastError = true)] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint ms, out IntPtr r);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr OpenProcess(uint a, bool i, uint pid);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr a, UIntPtr n, uint t, uint prot);
    [DllImport("kernel32", SetLastError = true)] static extern bool VirtualFreeEx(IntPtr p, IntPtr a, UIntPtr n, uint t);
    [DllImport("kernel32", SetLastError = true)] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, UIntPtr n, IntPtr got);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
    [DllImport("advapi32", SetLastError = true)] static extern bool OpenProcessToken(IntPtr p, uint a, out IntPtr t);
    [DllImport("advapi32", SetLastError = true)] static extern bool GetTokenInformation(IntPtr t, int c, IntPtr b, int n, out int need);
    [DllImport("advapi32")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint i);
    [DllImport("advapi32")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);

    static string Error() { int e = Marshal.GetLastWin32Error(); return e + " (" + new Win32Exception(e).Message + ")"; }

    public static string Integrity(uint pid) {
        IntPtr p = OpenProcess(0x1000, false, pid), t = IntPtr.Zero;
        if (p == IntPtr.Zero) return "unknown, error " + Error();
        try {
            if (!OpenProcessToken(p, 8, out t)) return "unknown, error " + Error();
            int need; GetTokenInformation(t, 25, IntPtr.Zero, 0, out need);
            IntPtr b = Marshal.AllocHGlobal(need);
            try {
                if (!GetTokenInformation(t, 25, b, need, out need)) return "unknown, error " + Error();
                IntPtr sid = Marshal.ReadIntPtr(b);
                int n = Marshal.ReadByte(GetSidSubAuthorityCount(sid));
                return "0x" + Marshal.ReadInt32(GetSidSubAuthority(sid, (uint)(n - 1))).ToString("x");
            } finally { Marshal.FreeHGlobal(b); }
        } finally { if (t != IntPtr.Zero) CloseHandle(t); CloseHandle(p); }
    }

    static string Name(uint pid) {
        try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { return "?"; }
    }

    static string Describe(IntPtr h) {
        if (h == IntPtr.Zero) return "none";
        uint pid, band = 0; GetWindowThreadProcessId(h, out pid);
        try { GetWindowBand(h, out band); } catch { }
        return string.Format("0x{0:x} {1} (pid {2}, integrity {3}) visible={4} topmost={5} band={6}",
            h.ToInt64(), Name(pid), pid, Integrity(pid), IsWindowVisible(h), (GetWindowLong(h, -20) & 8) != 0, band);
    }

    public static List<string> Run() {
        var o = new List<string>();
        o.Add("Tray windows, front to back:");
        IntPtr explorer = IntPtr.Zero, first = IntPtr.Zero;
        // EnumWindows leaves out windows in a higher band, FindWindowEx does not.
        var listed = new HashSet<IntPtr>();
        EnumWindows((h, l) => { listed.Add(h); return true; }, IntPtr.Zero);
        foreach (string c in new[] { "Shell_TrayWnd", "NotifyIconOverflowWindow" }) {
            IntPtr h = IntPtr.Zero;
            for (int i = 0; i < 16 && (h = FindWindowEx(IntPtr.Zero, h, c, null)) != IntPtr.Zero; i++) {
                o.Add("  " + c + " " + Describe(h) + (listed.Contains(h) ? "" : "  <-- not in EnumWindows"));
                uint pid; GetWindowThreadProcessId(h, out pid);
                string name = Name(pid).ToLowerInvariant();
                if (c == "Shell_TrayWnd" && first == IntPtr.Zero && name != "lunar-ui") first = h;
                if (c == "Shell_TrayWnd" && explorer == IntPtr.Zero && name == "explorer") explorer = h;
            }
        }
        o.Add("Apps find: " + Describe(FindWindow("Shell_TrayWnd", null)));
        o.Add("Lunar takes for Explorer's: " + Describe(first) + (first == explorer ? "" : "  <-- NOT Explorer's"));

        IntPtr notify = first == IntPtr.Zero ? IntPtr.Zero : FindWindowEx(first, IntPtr.Zero, "TrayNotifyWnd", null);
        IntPtr pager = notify == IntPtr.Zero ? IntPtr.Zero : FindWindowEx(notify, IntPtr.Zero, "SysPager", null);
        IntPtr shown = pager == IntPtr.Zero ? IntPtr.Zero : FindWindowEx(pager, IntPtr.Zero, "ToolbarWindow32", null);
        IntPtr over = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "NotifyIconOverflowWindow", null);
        IntPtr hidden = over == IntPtr.Zero ? IntPtr.Zero : FindWindowEx(over, IntPtr.Zero, "ToolbarWindow32", null);
        o.Add(string.Format("Path: TrayNotifyWnd=0x{0:x} SysPager=0x{1:x} shown=0x{2:x} overflow=0x{3:x} its toolbar=0x{4:x}",
            notify.ToInt64(), pager.ToInt64(), shown.ToInt64(), over.ToInt64(), hidden.ToInt64()));

        foreach (IntPtr bar in new[] { shown, hidden }) {
            o.Add((bar == shown ? "Shown row" : "Overflow") + ":");
            if (bar == IntPtr.Zero) { o.Add("  no toolbar"); continue; }
            IntPtr count;
            if (SendMessageTimeout(bar, 0x418, IntPtr.Zero, IntPtr.Zero, 2, 2000, out count) == IntPtr.Zero) {
                o.Add("  asking for the count failed: " + Error()); continue;
            }
            o.Add("  " + count + " buttons");
            uint pid; GetWindowThreadProcessId(bar, out pid);
            IntPtr p = OpenProcess(0x8 | 0x10 | 0x20 | 0x400, false, pid);
            if (p == IntPtr.Zero) { o.Add("  opening pid " + pid + " failed: " + Error()); continue; }
            IntPtr mem = VirtualAllocEx(p, IntPtr.Zero, (UIntPtr)32, 0x1000, 4);
            if (mem == IntPtr.Zero) o.Add("  allocating in Explorer failed: " + Error());
            else {
                for (int i = 0; i < count.ToInt32(); i++) {
                    IntPtr got; var b = new byte[32]; var d = new byte[32];
                    SendMessageTimeout(bar, 0x417, (IntPtr)i, mem, 2, 2000, out got);
                    if (got == IntPtr.Zero) { o.Add("  " + i + ": no answer"); continue; }
                    if (!ReadProcessMemory(p, mem, b, (UIntPtr)32, IntPtr.Zero)) { o.Add("  " + i + ": reading the button failed: " + Error()); continue; }
                    if (!ReadProcessMemory(p, (IntPtr)BitConverter.ToInt64(b, 16), d, (UIntPtr)32, IntPtr.Zero)) { o.Add("  " + i + ": reading its data failed: " + Error()); continue; }
                    uint owner; GetWindowThreadProcessId((IntPtr)BitConverter.ToUInt32(d, 0), out owner);
                    o.Add(string.Format("  {0}: {1} state={2:x} window=0x{3:x} icon=0x{4:x}", i, Name(owner), b[8], BitConverter.ToUInt32(d, 0), BitConverter.ToUInt32(d, 24)));
                }
                VirtualFreeEx(p, mem, UIntPtr.Zero, 0x8000);
            }
            CloseHandle(p);
        }
        return o;
    }
}
'@

$os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
"Windows build $($os.CurrentBuildNumber).$($os.UBR); this shell: pid $PID, integrity $([TrayCheck]::Integrity($PID)), 64-bit=$([Environment]::Is64BitProcess)"
Get-Process lunar, lunar-ui, explorer -ErrorAction SilentlyContinue |
    ForEach-Object { "$($_.ProcessName) pid $($_.Id) session $($_.SessionId) integrity $([TrayCheck]::Integrity($_.Id)) since $($_.StartTime)" }
[TrayCheck]::Run()
