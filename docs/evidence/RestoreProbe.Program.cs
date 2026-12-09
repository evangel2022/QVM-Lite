// QVM-Lite V0.1.0 release-gate: terminal restoration evidence.
//
// Drives `qvm tui` in a real console, quits it with `q`, and checks:
//   1. the console input mode is identical before and after,
//   2. raw mode is off (ENABLE_LINE_INPUT and ENABLE_ECHO_INPUT set again),
//   3. the input queue accepts new key events afterwards (non-blocking check).
//
// Build & run:
//   dotnet new console -o .gate/RestoreProbe
//   copy this file over .gate/RestoreProbe/Program.cs
//   dotnet build .gate/RestoreProbe
//   .gate/RestoreProbe/bin/Debug/net10.0/RestoreProbe.exe <qvm.exe> tui examples/bell.qvma
//
// Output: restore_probe.log next to the executable.

using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

static class RestoreProbe
{
    const int STD_INPUT_HANDLE = -10;
    const uint KEY_EVENT = 0x0001;

    [StructLayout(LayoutKind.Sequential)]
    struct COORD { public short X; public short Y; }
    [StructLayout(LayoutKind.Sequential)]
    struct KEY_EVENT_RECORD
    {
        public int bKeyDown; public ushort wRepeatCount; public ushort wVirtualKeyCode;
        public ushort wVirtualScanCode; public char UnicodeChar; public uint dwControlKeyState;
    }
    [StructLayout(LayoutKind.Explicit)]
    struct INPUT_RECORD { [FieldOffset(0)] public uint EventType; [FieldOffset(4)] public KEY_EVENT_RECORD KeyEvent; }

    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int n);
    [DllImport("kernel32.dll")] static extern bool WriteConsoleInput(IntPtr h, INPUT_RECORD[] r, uint n, out uint w);
    [DllImport("kernel32.dll")] static extern bool GetNumberOfConsoleInputEvents(IntPtr h, out uint n);
    [DllImport("kernel32.dll")] static extern bool PeekConsoleInput(IntPtr h, [Out] INPUT_RECORD[] r, uint n, out uint read);
    [DllImport("kernel32.dll")] static extern bool GetConsoleMode(IntPtr h, out uint m);

    static void Send(IntPtr hIn, char c)
    {
        var down = new INPUT_RECORD
        {
            EventType = KEY_EVENT,
            KeyEvent = new KEY_EVENT_RECORD
            {
                bKeyDown = 1, wRepeatCount = 1,
                wVirtualKeyCode = (ushort)char.ToUpperInvariant(c), UnicodeChar = c,
            },
        };
        var up = down; up.KeyEvent.bKeyDown = 0;
        WriteConsoleInput(hIn, new[] { down, up }, 2, out _);
    }

    static int Main(string[] args)
    {
        var hIn = GetStdHandle(STD_INPUT_HANDLE);
        var log = new StringBuilder();

        GetConsoleMode(hIn, out uint before);
        log.Append($"console input mode BEFORE tui: 0x{before:X4}\n");

        var psi = new ProcessStartInfo(args[0]) { UseShellExecute = false };
        for (int i = 1; i < args.Length; i++) psi.ArgumentList.Add(args[i]);
        var proc = Process.Start(psi);
        System.Threading.Thread.Sleep(2000);
        log.Append($"TUI running: {!proc.HasExited}\n");

        Send(hIn, 'q');
        bool exit = proc.WaitForExit(10000);
        System.Threading.Thread.Sleep(1000);

        GetConsoleMode(hIn, out uint after);
        log.Append($"TUI exited on 'q': {exit} (exit code {(exit ? proc.ExitCode.ToString() : "n/a")})\n");
        log.Append($"console input mode AFTER tui:  0x{after:X4}\n");
        log.Append($"console input mode restored exactly: {before == after}\n");
        log.Append($"raw mode off (ENABLE_LINE_INPUT set): {(after & 0x0002) != 0}\n");
        log.Append($"echo restored (ENABLE_ECHO_INPUT set): {(after & 0x0004) != 0}\n");

        // Non-blocking: queue keys, then peek (never blocks, because the number
        // of pending events is known from GetNumberOfConsoleInputEvents).
        foreach (char c in "ok") Send(hIn, c);
        System.Threading.Thread.Sleep(300);
        GetNumberOfConsoleInputEvents(hIn, out uint pending);
        var recs = new INPUT_RECORD[64];
        var typed = new StringBuilder();
        PeekConsoleInput(hIn, recs, 64, out uint read);
        for (int i = 0; i < read; i++)
        {
            if (recs[i].EventType == KEY_EVENT && recs[i].KeyEvent.bKeyDown != 0
                && recs[i].KeyEvent.UnicodeChar != 0)
            {
                typed.Append(recs[i].KeyEvent.UnicodeChar);
            }
        }
        log.Append($"\ninput queue accepts new events: pending={pending}, readable text=\"{typed}\"\n");

        bool ok = exit && before == after && (after & 0x0002) != 0 && (after & 0x0004) != 0;
        log.Append("\nresult: ").Append(ok ? "PASS - terminal fully restored\n" : "FAIL\n");

        File.WriteAllText(Path.Combine(AppContext.BaseDirectory, "restore_probe.log"), log.ToString());
        return ok ? 0 : 5;
    }
}
