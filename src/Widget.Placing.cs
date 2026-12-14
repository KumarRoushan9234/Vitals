using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Vitals
{
    // Where the widget sits on screen.
    public sealed partial class Widget
    {
        // Grows or shrinks towards the screen corner the widget is nearest to.
        private void Reshape()
        {
            Rectangle screen = Screen.FromRectangle(Bounds).Bounds;
            var target = new Rectangle(Placement.Resize(Bounds, PixelSize(), screen), PixelSize());
            if (settings.Free.HasValue)
                settings.Free = Placement.Resize(new Rectangle(settings.Free.Value, Size), target.Size, screen);
            if (settings.Pinned.HasValue)
                settings.Pinned = Placement.Resize(new Rectangle(settings.Pinned.Value, Size), target.Size, screen);
            SaveSettings();
            if (Visible && AnimationsEnabled())
            {
                morphFrom = Bounds;
                morphTo = target;
                morph.Restart();
                Run(FrameMs);
            }
            else
            {
                Bounds = target;
                Place(true);
            }
            Invalidate();
        }

        private void Reposition()
        {
            // A lost mouse-up must not leave the widget stuck in a drag.
            if ((MouseButtons & MouseButtons.Left) == 0) dragOffset = null;
            // Never move from under the pointer, during a drag or mid-animation.
            if (dragOffset.HasValue || morph.IsRunning || Bounds.Contains(Cursor.Position)) return;
            Place(++ticks % TopmostTicks == 0);
        }

        private void Place(bool raise)
        {
            Point target = Placement.Choose(settings, SystemInformation.VirtualScreen, Screen.PrimaryScreen.Bounds,
                Desktop.Taskbar(), Desktop.IsFullscreenAppActive(), Size, theme.Px(10));
            // Only touch the window to move it, or now and then so other topmost windows do not bury us.
            if (!raise && target == Location) return;
            SetWindowPos(Handle, new IntPtr(-1), target.X, target.Y, 0, 0, 0x0001 | 0x0010);
        }

        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    }
}
