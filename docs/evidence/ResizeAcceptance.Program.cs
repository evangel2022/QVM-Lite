// QVM-Lite V0.1.0 — real-terminal WINDOW RESIZE acceptance driver.
//
// Runs `qvm tui` in a REAL console window (conhost) and performs genuine OS
// window resizes by resizing the console window's HWND (MoveWindow /
// SetWindowPos). conhost then reflows the console geometry, and the TUI picks
// up the new size on its next frame — exactly what happens when a human drags
// the window border.
//
// Why this is a real resize and not a simulation:
//   * the console window belongs to the OS (conhost has an HWND);
//   * resizes change the physical OS window, and the console window geometry
//     observed via GetConsoleScreenBufferInfo changes with it;
//   * the verification reads the actual screen buffer back with
//     ReadConsoleOutputCharacter;
//   * SetConsoleWindowInfo() is *not* used: it returns success but has no
//     effect while another process drives the console (verified empirically).
//
// Character cell size is measured up-front (OS client px / console cols) so the
// requested console size in cells is converted to the exact pixel size.
//
// Output: resize_acceptance.log next to the executable.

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
    [StructLayout(LayoutKind.Sequential)]
    struct RECT { public int Left, Top, Right, Bottom; }

    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int n);
    [DllImport("kernel32.dll")] static extern bool GetConsoleScreenBufferInfo(IntPtr h, out CONSOLE_SCREEN_BUFFER_INFO i);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool ReadConsoleOutputCharacter(IntPtr h, StringBuilder b, uint len, COORD c, out uint r);
    [DllImport("kernel32.dll")] static extern bool WriteConsoleInput(IntPtr h, INPUT_RECORD[] r, uint n, out uint w);
    [DllImport("kernel32.dll")] static extern bool GetConsoleMode(IntPtr h, out uint m);
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool repaint);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);

    static (int w, int h) ConsoleSize(IntPtr hOut)
    {
        GetConsoleScreenBufferInfo(hOut, out var i);
        return (i.srWindow.Right - i.srWindow.Left + 1, i.srWindow.Bottom - i.srWindow.Top + 1);
    }

    static string Capture(IntPtr hOut, out int w, out int h)
    {
        GetConsoleScreenBufferInfo(hOut, out var info);
        short left = info.srWindow.Left, top = info.srWindow.Top;
        w = info.srWindow.Right - left + 1;
        h = info.srWindow.Bottom - top + 1;
        var sb = new StringBuilder();
        var buf = new StringBuilder(w + 4);
        for (short y = 0; y < h; y++)
        {
            buf.Clear();
            ReadConsoleOutputCharacter(hOut, buf, (uint)w, new COORD { X = left, Y = (short)(top + y) }, out uint read);
            sb.Append(buf.ToString(0, (int)read).TrimEnd('\0', ' ')).Append('\n');
        }
        return sb.ToString();
    }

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
        var logPath = Path.Combine(AppContext.BaseDirectory, "resize_acceptance.log");
        var log = new StringBuilder();
        var hOut = GetStdHandle(STD_OUTPUT_HANDLE);
        var hIn = GetStdHandle(STD_INPUT_HANDLE);
        if (!GetConsoleScreenBufferInfo(hOut, out var info0))
        {
            File.WriteAllText(logPath, "ERROR: no real console attached\n");
            return 2;
        }
        var hwnd = GetConsoleWindow();

        // --- measure the character cell size in pixels ----------------------
        var (c0w, c0h) = ConsoleSize(hOut);
        GetWindowRect(hwnd, out var wr0);
        GetClientRect(hwnd, out var cr0);
        int chromeW = (wr0.Right - wr0.Left) - (cr0.Right - cr0.Left);
        int chromeH = (wr0.Bottom - wr0.Top) - (cr0.Bottom - cr0.Top);
        double cellW = (double)(cr0.Right - cr0.Left) / c0w;
        double cellH = (double)(cr0.Bottom - cr0.Top) / c0h;

        log.Append("=== environment ===\n");
        log.Append($"console window at start : {c0w}x{c0h} cells\n");
        log.Append($"console HWND            : 0x{hwnd:X}\n");
        log.Append($"OS window rect          : {wr0.Right - wr0.Left}x{wr0.Bottom - wr0.Top} px\n");
        log.Append($"OS client rect          : {cr0.Right - cr0.Left}x{cr0.Bottom - cr0.Top} px\n");
        log.Append($"measured cell size      : {cellW:F2} x {cellH:F2} px (chrome {chromeW}x{chromeH} px)\n");

        var psi = new ProcessStartInfo(args[0]) { UseShellExecute = false };
        for (int i = 1; i < args.Length; i++) psi.ArgumentList.Add(args[i]);
        var proc = Process.Start(psi);
        if (proc == null) { File.WriteAllText(logPath, "ERROR: start failed\n"); return 3; }
        System.Threading.Thread.Sleep(2500);

        string Snap(string label, out int sw, out int sh)
        {
            var body = Capture(hOut, out sw, out sh);
            log.Append($"\n===== {label} (actual window {sw}x{sh}) =====\n{body}");
            log.Append($"alive: {!proc.HasExited}\n");
            return body;
        }

        /// Resize the real console window to approximately `cols` x `rows` cells.
        (int, int) ResizeTo(int cols, int rows)
        {
            int pxW = (int)Math.Round(cols * cellW) + chromeW;
            int pxH = (int)Math.Round(rows * cellH) + chromeH;
            SetWindowPos(hwnd, IntPtr.Zero, 40, 40, pxW, pxH, 0x0000 | 0x0004 /* SWP_NOZORDER|SWP_NOACTIVATE */);
            System.Threading.Thread.Sleep(1100); // let conhost reflow + TUI redraw
            var size = ConsoleSize(hOut);
            log.Append($"\n--- resize request {cols}x{rows} cells -> OS {pxW}x{pxH} px -> actual console {size.w}x{size.h}\n");
            return size;
        }

        Snap("00-startup-120x30", out _, out _);

        // ---- the required sequence ----------------------------------------
        var plan = new (int cols, int rows, string label)[]
        {
            (100, 30, "01-resize-to-100x30"),
            (80,  24, "02-resize-to-80x24"),
            (50,  15, "03-resize-to-50x15"),
            (120, 30, "04-restore-to-120x30"),
            (140, 40, "05-grow-to-140x40"),
        };
        foreach (var (cols, rows, label) in plan)
        {
            ResizeTo(cols, rows);
            Snap(label, out _, out _);
        }

        // ---- keys still work after all the resizes -------------------------
        Send(hIn, 's'); System.Threading.Thread.Sleep(900);  Snap("06-step-after-resizes", out _, out _);
        Send(hIn, 'r'); System.Threading.Thread.Sleep(1300); Snap("07-run-after-resizes", out _, out _);
        Send(hIn, 'p'); System.Threading.Thread.Sleep(700);  Snap("08-pause-after-resizes", out _, out _);
        Send(hIn, 'h'); System.Threading.Thread.Sleep(700);  Snap("09-help-after-resizes", out _, out _);
        Send(hIn, 'h'); System.Threading.Thread.Sleep(500);

        // ---- very small window (Tiny tier) then back -----------------------
        ResizeTo(34, 9);
        Snap("10-tiny-window", out _, out _);
        ResizeTo(120, 30);
        Snap("11-back-to-120x30", out _, out _);

        // ---- quit + terminal restoration ----------------------------------
        Send(hIn, 'q');
        bool exited = proc.WaitForExit(10000);
        System.Threading.Thread.Sleep(800);
        GetConsoleMode(hIn, out uint mode);
        log.Append($"\n=== quit ===\nprocess exited: {exited}\nexit code: {(exited ? proc.ExitCode.ToString() : "still-running")}\n");
        log.Append($"console input mode after exit : 0x{mode:X4}\n");
        log.Append($"  ENABLE_LINE_INPUT     : {(mode & 0x0002) != 0}\n");
        log.Append($"  ENABLE_ECHO_INPUT     : {(mode & 0x0004) != 0}\n");
        log.Append($"  ENABLE_PROCESSED_INPUT: {(mode & 0x0001) != 0}\n");
        var finalSize = ConsoleSize(hOut);
        log.Append($"console window after exit: {finalSize.w}x{finalSize.h}\n");

        File.WriteAllText(logPath, log.ToString());
        return exited ? 0 : 4;
    }
}
