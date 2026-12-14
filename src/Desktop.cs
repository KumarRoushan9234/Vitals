using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

namespace Vitals
{
    // Questions about the Windows shell: where the taskbar is and whether something covers the screen.
    public static class Desktop
    {
        private const int WsCaption = 0x00C00000;
        private const int GwlStyle = -16;
        private static readonly string[] ShellClasses =
            { "Progman", "WorkerW", "Shell_TrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow" };

        public static Rectangle Taskbar()
        {
            Rect bar;
            IntPtr taskbar = FindWindow("Shell_TrayWnd", null);
            if (taskbar == IntPtr.Zero || !GetWindowRect(taskbar, out bar)) return Rectangle.Empty;
            return bar.ToRectangle();
        }

        public static bool IsFullscreenAppActive()
        {
            IntPtr window = GetForegroundWindow();
            Rect rect;
            if (window == IntPtr.Zero || !GetWindowRect(window, out rect)) return false;
            var name = new StringBuilder(256);
            GetClassName(window, name, name.Capacity);
            if (Array.IndexOf(ShellClasses, name.ToString()) >= 0) return false;
            // A maximized window with a title bar is not fullscreen, even when it covers the whole screen.
            bool maximized = IsZoomed(window) && (GetWindowLong(window, GwlStyle) & WsCaption) == WsCaption;
            return !maximized && rect.ToRectangle().Contains(Screen.PrimaryScreen.Bounds);
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct Rect
        {
            public int Left, Top, Right, Bottom;
            public Rectangle ToRectangle() { return Rectangle.FromLTRB(Left, Top, Right, Bottom); }
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr FindWindow(string className, string title);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClassName(IntPtr window, StringBuilder name, int capacity);

        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr window, out Rect rect);

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();

        [DllImport("user32.dll")]
        private static extern bool IsZoomed(IntPtr window);

        [DllImport("user32.dll")]
        private static extern int GetWindowLong(IntPtr window, int index);
    }
}
