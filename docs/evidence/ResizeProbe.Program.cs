// QVM-Lite V0.1.0 release-gate: window-resize evidence (attempt).
//
// Tries to resize the console window while `qvm tui` is running, then captures
// the result. In the gate environment the host accepted the API calls but kept
// the window at its initial size, which is why interactive resize is recorded as
// NOT VERIFIED and the resize code path is covered by
// `crates/qvm-tui/tests/resize_acceptance.rs` instead.
//
// Build & run:
//   dotnet new console -o .gate/ResizeProbe
//   copy this file over .gate/ResizeProbe/Program.cs
//   dotnet build .gate/ResizeProbe
//   .gate/ResizeProbe/bin/Debug/net10.0/ResizeProbe.exe <qvm.exe> tui examples/bell.qvma
//
// Output: resize_probe.log next to the executable.

using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

static class ResizeProbe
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
    [DllImport("kernel32.dll")] static extern bool SetConsoleScreenBufferSize(IntPtr h, COORD s);
    [DllImport("kernel32.dll")] static extern bool SetConsoleWindowInfo(IntPtr h, bool absolute, ref SMALL_RECT r);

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

    static string Dump(IntPtr hOut, out int w, out int h)
    {
        GetConsoleScreenBufferInfo(hOut, out var info);
        w = info.srWindow.Right - info.srWindow.Left + 1;
        h = info.srWindow.Bottom - info.srWindow.Top + 1;
        var sb = new StringBuilder();
        var buf = new StringBuilder(w + 4);
        for (short y = 0; y < h; y++)
        {
            buf.Clear();
            ReadConsoleOutputCharacter(hOut, buf, (uint)w, new COORD { X = info.srWindow.Left, Y = (short)(info.srWindow.Top + y) }, out uint read);
            sb.Append(buf.ToString(0, (int)read).TrimEnd('\0')).Append('\n');
        }
        return sb.ToString();
    }

    static bool Resize(IntPtr hOut, int w, int h)
    {
        GetConsoleScreenBufferInfo(hOut, out var info);
        var r = new SMALL_RECT
        {
            Left = 0, Top = 0,
            Right = (short)(Math.Min(w, info.dwSize.X) - 1),
            Bottom = (short)(Math.Min(h, info.dwSize.Y) - 1),
        };
        SetConsoleWindowInfo(hOut, true, ref r);
        System.Threading.Thread.Sleep(150);
        bool okBuf = SetConsoleScreenBufferSize(hOut, new COORD { X = (short)w, Y = (short)h });
        System.Threading.Thread.Sleep(150);
        r.Right = (short)(w - 1);
        r.Bottom = (short)(h - 1);
        bool okWin = SetConsoleWindowInfo(hOut, true, ref r);
        return okBuf || okWin;
    }

    static int Main(string[] args)
    {
        var hIn = GetStdHandle(STD_INPUT_HANDLE);
        var hOut = GetStdHandle(STD_OUTPUT_HANDLE);
        var log = new StringBuilder();

        var psi = new ProcessStartInfo(args[0]) { UseShellExecute = false };
        for (int i = 1; i < args.Length; i++) psi.ArgumentList.Add(args[i]);
        var proc = Process.Start(psi);
        System.Threading.Thread.Sleep(2000);

        var initial = Dump(hOut, out int w0, out int h0);
        log.Append($"===== initial =====\n{initial}\ninitial size: {w0}x{h0}\n");

        foreach (var (tw, th) in new[] { (100, 28), (140, 40) })
        {
            bool ok = Resize(hOut, tw, th);
            System.Threading.Thread.Sleep(1400);
            var shot = Dump(hOut, out int w1, out int h1);
            log.Append($"\n===== resize to {tw}x{th} (api_ok={ok}) -> actual {w1}x{h1} =====\n{shot}\n");
        }

        Send(hIn, 's');
        System.Threading.Thread.Sleep(1200);
        log.Append($"\n===== step after resize =====\n{Dump(hOut, out int w2, out int h2)}\nfinal size: {w2}x{h2}\n");

        Send(hIn, 'q');
        bool exit = proc.WaitForExit(8000);
        log.Append($"quit after resize: {exit} (exit code {(exit ? proc.ExitCode.ToString() : "n/a")})\n");

        File.WriteAllText(Path.Combine(AppContext.BaseDirectory, "resize_probe.log"), log.ToString());
        return exit ? 0 : 5;
    }
}
