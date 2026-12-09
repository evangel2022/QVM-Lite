// QVM-Lite V0.1.0 release-gate TUI driver.
//
// Hosts a REAL Windows console window, starts `qvm tui` attached to it, injects
// genuine KEY_EVENT records and reads the console character cells back with
// ReadConsoleOutputCharacter. The captured text is therefore the actual
// terminal screen buffer of a real terminal host, not a TestBackend simulation.
//
// Build & run (from the repository root):
//   dotnet new console -o .gate/TuiProbe
//   copy this file over .gate/TuiProbe/Program.cs
//   dotnet build .gate/TuiProbe
//   .gate/TuiProbe/bin/Debug/net10.0/TuiProbe.exe <qvm.exe> tui examples/bell.qvma
//
// Output: tui_probe.log next to the executable.
//
// NOTE: this process must not write to the console while the TUI owns the
// screen, so all diagnostics go to the log file only.

using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

static class Program
{
    const int STD_INPUT_HANDLE = -10;
    const int STD_OUTPUT_HANDLE = -11;
    const uint KEY_EVENT = 0x0001;

    [StructLayout(LayoutKind.Sequential)]
    struct COORD { public short X; public short Y; }
    [StructLayout(LayoutKind.Sequential)]
    struct SMALL_RECT { public short Left; public short Top; public short Right; public short Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct CONSOLE_SCREEN_BUFFER_INFO
    {
        public COORD dwSize; public COORD dwCursorPosition; public ushort wAttributes;
        public SMALL_RECT srWindow; public COORD dwMaximumWindowSize;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct KEY_EVENT_RECORD
    {
        public int bKeyDown; public ushort wRepeatCount; public ushort wVirtualKeyCode;
        public ushort wVirtualScanCode; public char UnicodeChar; public uint dwControlKeyState;
    }
    [StructLayout(LayoutKind.Explicit)]
    struct INPUT_RECORD { [FieldOffset(0)] public uint EventType; [FieldOffset(4)] public KEY_EVENT_RECORD KeyEvent; }

    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int n);
    [DllImport("kernel32.dll")] static extern bool GetConsoleScreenBufferInfo(IntPtr h, out CONSOLE_SCREEN_BUFFER_INFO i);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool ReadConsoleOutputCharacter(IntPtr h, StringBuilder b, uint len, COORD c, out uint r);
    [DllImport("kernel32.dll")] static extern bool WriteConsoleInput(IntPtr h, INPUT_RECORD[] r, uint n, out uint w);

    static string Capture(IntPtr hOut)
    {
        if (!GetConsoleScreenBufferInfo(hOut, out var info)) return "<no console>";
        short left = info.srWindow.Left, top = info.srWindow.Top;
        int width = info.srWindow.Right - left + 1;
        int height = info.srWindow.Bottom - top + 1;
        var sb = new StringBuilder();
        var buf = new StringBuilder(width + 4);
        for (short y = 0; y < height; y++)
        {
            buf.Clear();
            ReadConsoleOutputCharacter(hOut, buf, (uint)width, new COORD { X = left, Y = (short)(top + y) }, out uint read);
            sb.Append(buf.ToString(0, (int)read).TrimEnd('\0')).Append('\n');
        }
        return sb.ToString();
    }

    static void SendKey(IntPtr hIn, char ch)
    {
        var down = new INPUT_RECORD
        {
            EventType = KEY_EVENT,
            KeyEvent = new KEY_EVENT_RECORD
            {
                bKeyDown = 1, wRepeatCount = 1,
                wVirtualKeyCode = (ushort)char.ToUpperInvariant(ch), UnicodeChar = ch,
            },
        };
        var up = down; up.KeyEvent.bKeyDown = 0;
        WriteConsoleInput(hIn, new[] { down, up }, 2, out _);
    }

    static int Main(string[] args)
    {
        var logPath = Path.Combine(AppContext.BaseDirectory, "tui_probe.log");
        var log = new StringBuilder();
        var hOut = GetStdHandle(STD_OUTPUT_HANDLE);
        var hIn = GetStdHandle(STD_INPUT_HANDLE);
        if (!GetConsoleScreenBufferInfo(hOut, out var info))
        {
            File.WriteAllText(logPath, "ERROR: no real console attached\n");
            return 2;
        }
        Console.Title = "qvm tui (release gate)";
        log.Append($"console window: {info.srWindow.Right - info.srWindow.Left + 1}x{info.srWindow.Bottom - info.srWindow.Top + 1}\n");

        var psi = new ProcessStartInfo(args[0]) { UseShellExecute = false };
        for (int i = 1; i < args.Length; i++) psi.ArgumentList.Add(args[i]);
        var proc = Process.Start(psi);
        if (proc == null) { File.WriteAllText(logPath, "ERROR: failed to start\n"); return 3; }

        void Snap(string label)
        {
            log.Append($"\n===== {label} =====\n");
            log.Append(Capture(hOut));
        }

        System.Threading.Thread.Sleep(2000);
        Snap("01-startup");
        SendKey(hIn, 's'); System.Threading.Thread.Sleep(1000); Snap("02-after-S");
        SendKey(hIn, 's'); System.Threading.Thread.Sleep(1000); Snap("03-after-S-again");
        SendKey(hIn, 'r'); System.Threading.Thread.Sleep(1500); Snap("04-after-R");
        SendKey(hIn, 'p'); System.Threading.Thread.Sleep(600);  Snap("05-after-P");
        SendKey(hIn, 'h'); System.Threading.Thread.Sleep(600);  Snap("06-after-H");
        SendKey(hIn, 'h'); System.Threading.Thread.Sleep(600);
        SendKey(hIn, 'q');
        bool exited = proc.WaitForExit(8000);
        System.Threading.Thread.Sleep(800);
        Snap("07-after-Q");
        log.Append($"\nprocess exited: {exited}\nexit code: {(exited ? proc.ExitCode.ToString() : "still-running")}\n");

        File.WriteAllText(logPath, log.ToString());
        return exited ? 0 : 4;
    }
}
