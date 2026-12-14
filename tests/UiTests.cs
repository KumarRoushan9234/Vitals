// Drives the real widget and popup on a separate, invisible Windows desktop, so nothing appears on screen
// and the real taskbar cannot move things around. Usage: UiTests.exe path\to\Vitals.exe
using System;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

internal static class UiTests
{
    private const BindingFlags All = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
    private const int ExTopmost = 0x8, ExTransparent = 0x20, ExLayered = 0x80000, ExNoActivate = 0x08000000;
    private static Form widget;
    private static int failures;

    private static int Main(string[] args)
    {
        int result = 1;
        var thread = new Thread(delegate()
        {
            // Must happen before this thread owns any window.
            IntPtr desktop = CreateDesktop("VitalsTests", IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
            if (desktop == IntPtr.Zero || !SetThreadDesktop(desktop)) { Console.WriteLine("FAIL no test desktop"); return; }
            result = Run(Path.GetFullPath(args[0]));
        });
        thread.Start();
        thread.Join();
        return result;
    }

    private static int Run(string app)
    {
        SetProcessDPIAware();
        string settings = Path.Combine(Application.StartupPath, "settings.txt");
        File.Delete(settings);
        widget = (Form)Activator.CreateInstance(Assembly.LoadFrom(app).GetType("Vitals.Widget"));
        try
        {
            widget.Show();
            Pump(300);
            Shapes();
            ClickThrough();
            LockAndPopup();
            HideAndQuit();
        }
        finally
        {
            if (!widget.IsDisposed) widget.Close();
            File.Delete(settings);
        }
        Console.WriteLine(failures == 0 ? "all window tests passed" : failures + " window tests failed");
        return failures == 0 ? 0 : 1;
    }

    private static void Shapes()
    {
        Size full = widget.Size;
        var corner = new Point(widget.Right, widget.Bottom);
        Press(Centre("MinimiseArea"), MouseButtons.Left);
        Pump(600);
        Check("minimise button shrinks it towards its corner",
              (bool)Get("Mini") && widget.Width < full.Width && new Point(widget.Right, widget.Bottom) == corner);
        Press(new Point(5, 5), MouseButtons.Left);
        Pump(600);
        Check("a click on mini restores it", !(bool)Get("Mini") && widget.Size == full);
        Set("Vertical", true);
        Pump(600);
        Check("vertical is tall and narrow", widget.Height > widget.Width);
        Set("Vertical", false);
        Pump(600);
    }

    private static void ClickThrough()
    {
        foreach (bool mini in new[] { false, true })
        foreach (bool vertical in new[] { false, true })
        {
            string shape = " (mini " + mini + ", vertical " + vertical + ")";
            Set("Mini", mini);
            Set("Vertical", vertical);
            Set("ClickThrough", true);
            Pump(600);
            var grip = (Rectangle)Get("GripArea");
            var centre = new Point(grip.X + grip.Width / 2, grip.Y + grip.Height / 2);
            Check("grip is inside the widget" + shape, new Rectangle(Point.Empty, widget.Size).Contains(grip));
            Call("FollowPointer", widget.PointToScreen(new Point(5, 5)));
            Check("clicks pass through the readings" + shape, Has(ExTransparent));
            Call("FollowPointer", widget.PointToScreen(centre));
            Check("the grip takes the mouse" + shape, !Has(ExTransparent));
            Press(centre, MouseButtons.Left);
            Check("the grip opens the popup" + shape, Popup() != null && (bool)Get("Mini") == mini);
            Press(centre, MouseButtons.Left);
            Check("a second click closes it" + shape, Popup() == null);
            Set("ClickThrough", false);
            Check("click-through switches off" + shape, !Has(ExTransparent));
        }
        Set("Mini", false);
        Set("Vertical", false);

        Set("OpacityPercent", 70);
        Set("ClickThrough", true);
        Call("FollowPointer", widget.PointToScreen(new Point(5, 5)));
        uint key, flags;
        byte alpha;
        Check("switching click-through keeps opacity, top-most and no-activate",
              Has(ExLayered) && Has(ExTopmost) && Has(ExNoActivate)
              && GetLayeredWindowAttributes(widget.Handle, out key, out alpha, out flags) && Math.Abs(alpha - 178) <= 2);
        Set("ClickThrough", false);
        Set("OpacityPercent", 100);
        Pump(600);
    }

    private static void LockAndPopup()
    {
        Set("Locked", true);
        Point pinned = widget.Location;
        Press(new Point(30, 30), MouseButtons.Left);
        Check("locked: a click opens the popup", Popup() != null && widget.Location == pinned);
        Press(new Point(30, 30), MouseButtons.Left);
        Check("locked: a second click closes it", Popup() == null);
        Set("Locked", false);

        Call("NoteDismissed");
        Call("TrayClick", MouseButtons.Left);
        Check("the tray click that closed the popup does not reopen it", Popup() == null);
        Thread.Sleep(600);
        Call("TrayClick", MouseButtons.Left);
        Form popup = Popup();
        Check("a later tray click opens it", popup != null);
        if (popup == null) return;
        int folded = popup.Height;
        popup.GetType().GetMethod("Unfold", All).Invoke(popup, new object[] { 10 });
        Check("settings unfold", popup.Height > folded);
        popup.Close();
    }

    private static void HideAndQuit()
    {
        Action cross = delegate { Press(Centre("CloseArea"), MouseButtons.Left); };
        cross();
        Check("the cross hides the widget and keeps it alive",
              !widget.IsDisposed && !widget.Visible && (bool)Get("Hidden"));
        var note = (Form)widget.GetType().GetField("note", All).GetValue(widget);
        Check("a small note says it is still running", note != null && note.Visible && note.Width < 400 && note.Height < 80);
        Pump(400);
        if (note != null)
        {
            var picture = new Bitmap(note.Width, note.Height);
            note.DrawToBitmap(picture, new Rectangle(Point.Empty, note.Size));
            picture.Save(Path.Combine(Application.StartupPath, "note.png"));
        }
        Call("TrayClick", MouseButtons.Left);
        Check("a tray click brings back just the widget", widget.Visible && !(bool)Get("Hidden") && Popup() == null);
        Check("and the note goes away", widget.GetType().GetField("note", All).GetValue(widget) == null);
        cross();
        Call("TrayClick", MouseButtons.Right);
        Check("a tray right-click opens the popup", !widget.Visible && Popup() != null);
        Popup().Close();
        // What a second start of Vitals does.
        using (var again = new EventWaitHandle(false, EventResetMode.AutoReset, "Vitals.Show")) again.Set();
        Pump(800);
        Check("starting Vitals again brings it back", widget.Visible && !(bool)Get("Hidden"));
        widget.Close();
        Check("closing from the popup ends it", widget.IsDisposed);
    }

    private static void Check(string name, bool passed)
    {
        if (!passed) failures++;
        Console.WriteLine((passed ? "ok   " : "FAIL ") + name);
    }

    // Lets timers run, so animations finish.
    private static void Pump(int milliseconds)
    {
        for (int end = Environment.TickCount + milliseconds; Environment.TickCount < end; Thread.Sleep(10))
            Application.DoEvents();
    }

    private static object Get(string name) { return widget.GetType().GetProperty(name, All).GetValue(widget, null); }
    private static void Set(string name, object value) { widget.GetType().GetProperty(name).SetValue(widget, value, null); }
    private static void Call(string name, params object[] args) { widget.GetType().GetMethod(name, All).Invoke(widget, args); }
    private static Form Popup() { return (Form)widget.GetType().GetField("panel", All).GetValue(widget); }
    private static bool Has(int style) { return (GetWindowLong(widget.Handle, -20) & style) != 0; }

    private static Point Centre(string area)
    {
        var box = (Rectangle)Get(area);
        return new Point(box.X + box.Width / 2, box.Y + box.Height / 2);
    }

    private static void Press(Point at, MouseButtons button)
    {
        var e = new MouseEventArgs(button, 1, at.X, at.Y, 0);
        Call("OnMouseDown", e);
        Call("OnMouseUp", e);
    }

    [DllImport("user32.dll")] private static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] private static extern int GetWindowLong(IntPtr window, int index);
    [DllImport("user32.dll")] private static extern bool SetThreadDesktop(IntPtr desktop);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);

    [DllImport("user32.dll")]
    private static extern bool GetLayeredWindowAttributes(IntPtr window, out uint key, out byte alpha, out uint flags);
}
