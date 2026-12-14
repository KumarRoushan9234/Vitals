using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Vitals
{
    // Clicking, dragging, the tray icon and opening the popup.
    public sealed partial class Widget
    {
        protected override void OnMouseEnter(EventArgs e)
        {
            hovered = true;
            Invalidate();
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hovered = false;
            Invalidate();
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            panelWasOpen = panel != null;
            if (e.Button != MouseButtons.Left || Locked || MinimiseArea.Contains(e.Location) || CloseArea.Contains(e.Location)
                || GripArea.Contains(e.Location)) return;
            // Only the foreground window can capture the mouse; without this a fast drag slips off.
            focusBeforeDrag = GetForegroundWindow();
            SetForegroundWindow(Handle);
            Capture = true;
            dragOffset = e.Location;
            dragged = false;
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            if (!dragOffset.HasValue) return;
            var next = new Point(Cursor.Position.X - dragOffset.Value.X, Cursor.Position.Y - dragOffset.Value.Y);
            if (!dragged && Math.Abs(next.X - Left) + Math.Abs(next.Y - Top) < SystemInformation.DragSize.Width) return;
            dragged = true;
            Location = next;
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            bool wasDrag = dragged;
            dragOffset = null;
            dragged = false;
            if (wasDrag)
            {
                settings.Free = Location;
                SaveSettings();
                Place(true);
                SetForegroundWindow(focusBeforeDrag);
                return;
            }
            if (e.Button == MouseButtons.Right) ClickPopup();
            else if (e.Button != MouseButtons.Left) return;
            else if (GripArea.Contains(e.Location)) ClickPopup();
            else if (CloseArea.Contains(e.Location)) Conceal();
            else if (MinimiseArea.Contains(e.Location)) Mini = true;
            else if (Mini) Mini = false;
            else ClickPopup();
        }

        public void NoteDismissed() { dismissed.Restart(); }

        // A click on the widget toggles the popup; if it has just closed by losing focus, leave it closed.
        private void ClickPopup()
        {
            if (panel != null || !panelWasOpen) TogglePanel();
        }

        private void TrayClick(MouseButtons button)
        {
            bool sameClick = dismissed.IsRunning && dismissed.ElapsedMilliseconds < SameClickMs;
            dismissed.Reset();
            // While hidden, a plain click brings the widget back; a right click still opens the popup.
            if (Hidden && button == MouseButtons.Left) { Reveal(); return; }
            if (sameClick) return;
            if (Hidden) ReadSensors(); // the popup shows current figures
            TogglePanel();
        }

        private void TogglePanel()
        {
            if (panel != null)
            {
                panel.Close();
                return;
            }
            panel = new Panel(this, theme);
            panel.FormClosed += delegate { panel = null; };
            panel.ShowAbove(Bounds);
        }

        private Rectangle CloseArea
        {
            get
            {
                if (settings.Mini || settings.ClickThrough) return Rectangle.Empty;
                int height = settings.Vertical ? 16 : CellHeight / 2;
                return new Rectangle(theme.Px(LogicalSize().Width - ButtonWidth), 0, theme.Px(ButtonWidth), theme.Px(height));
            }
        }

        private Rectangle MinimiseArea
        {
            get
            {
                Rectangle close = CloseArea;
                return close.IsEmpty ? close : new Rectangle(close.X, close.Bottom, close.Width, close.Height);
            }
        }

        // The one spot that still takes the mouse while click-through; a click there opens the popup.
        private Rectangle GripArea
        {
            get
            {
                if (!settings.ClickThrough) return Rectangle.Empty;
                Size size = LogicalSize();
                if (!settings.Mini)
                    return new Rectangle(theme.Px(size.Width - ButtonWidth), 0, theme.Px(ButtonWidth), theme.Px(size.Height));
                return settings.Vertical
                    ? new Rectangle(0, theme.Px(3 * MiniCellHeight), theme.Px(MiniCellWidth), theme.Px(MiniGripLength))
                    : new Rectangle(theme.Px(3 * MiniCellWidth), 0, theme.Px(MiniGripLength), theme.Px(MiniCellHeight));
            }
        }

        // While click-through, lets the mouse reach the widget only when the pointer is on the grip.
        private void FollowPointer(Point pointer)
        {
            PassThrough(settings.ClickThrough && !GripArea.Contains(PointToClient(pointer)));
        }

        private void PassThrough(bool on)
        {
            if (on == passThrough) return;
            passThrough = on;
            UpdateStyles();
        }

        [DllImport("user32.dll")]
        private static extern bool SetForegroundWindow(IntPtr window);

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();
    }
}
