using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.Text;

namespace Vitals
{
    public sealed class Settings
    {
        private static readonly string[] Known = { "free", "pinned", "clickThrough", "mini", "startup", "vertical", "opacity" };

        public Point? Free;   // where the user dragged it; null means the bottom right corner
        public Point? Pinned; // set while the position is locked; it then cannot be dragged
        public bool ClickThrough;
        public bool Vertical;
        public bool Mini;
        public bool Startup = true; // start with Windows, unless turned off
        public int Opacity = 100;
        private readonly List<string> others = new List<string>(); // settings only the Rust version knows

        public static Settings Parse(string text)
        {
            var settings = new Settings();
            foreach (string line in text.Split('\n'))
            {
                string[] pair = line.Trim().Split('=');
                if (pair.Length != 2) continue;
                if (Array.IndexOf(Known, pair[0]) < 0) settings.others.Add(line.Trim());
                int percent;
                if (pair[0] == "clickThrough") settings.ClickThrough = pair[1] == "1";
                if (pair[0] == "mini") settings.Mini = pair[1] == "1";
                if (pair[0] == "startup") settings.Startup = pair[1] != "0";
                if (pair[0] == "vertical") settings.Vertical = pair[1] == "1";
                // Never below 30: an invisible widget could not be found again.
                if (pair[0] == "opacity" && TryInt(pair[1], out percent)) settings.Opacity = Math.Max(30, Math.Min(100, percent));
                if (pair[0] == "free") settings.Free = ParsePoint(pair[1]);
                if (pair[0] == "pinned") settings.Pinned = ParsePoint(pair[1]);
            }
            return settings;
        }

        public string Serialize()
        {
            var text = new StringBuilder();
            Append(text, "free", Free);
            Append(text, "pinned", Pinned);
            text.Append("clickThrough=").Append(ClickThrough ? '1' : '0').Append('\n');
            text.Append("mini=").Append(Mini ? '1' : '0').Append('\n');
            text.Append("startup=").Append(Startup ? '1' : '0').Append('\n');
            text.Append("vertical=").Append(Vertical ? '1' : '0').Append('\n');
            text.Append("opacity=").Append(Opacity).Append('\n');
            foreach (string line in others) text.Append(line).Append('\n');
            return text.ToString();
        }

        private static void Append(StringBuilder text, string name, Point? point)
        {
            if (point.HasValue) text.Append(name).Append('=').Append(point.Value.X).Append(',').Append(point.Value.Y).Append('\n');
        }

        private static Point? ParsePoint(string value)
        {
            int x, y;
            string[] parts = value.Split(',');
            if (parts.Length != 2 || !TryInt(parts[0], out x) || !TryInt(parts[1], out y)) return null;
            return new Point(x, y);
        }

        private static bool TryInt(string value, out int number)
        {
            return int.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out number);
        }
    }

    public static class Placement
    {
        // The screen minus the taskbar, on whichever edge it sits. An auto-hidden one leaves only a sliver, so at
        // least half of it has to be on screen to count.
        public static Rectangle Room(Rectangle screen, Rectangle taskbar, bool fullscreen)
        {
            Rectangle visible = Rectangle.Intersect(screen, taskbar);
            bool flat = taskbar.Width > taskbar.Height;
            bool shown = flat ? visible.Height > 0 && visible.Height >= taskbar.Height / 2
                              : visible.Width > 0 && visible.Width >= taskbar.Width / 2;
            if (fullscreen || !shown) return screen;
            if (flat)
            {
                return taskbar.Top + taskbar.Height / 2 < screen.Top + screen.Height / 2
                    ? Rectangle.FromLTRB(screen.Left, taskbar.Bottom, screen.Right, screen.Bottom)
                    : Rectangle.FromLTRB(screen.Left, screen.Top, screen.Right, taskbar.Top);
            }
            return taskbar.Left + taskbar.Width / 2 < screen.Left + screen.Width / 2
                ? Rectangle.FromLTRB(taskbar.Right, screen.Top, screen.Right, screen.Bottom)
                : Rectangle.FromLTRB(screen.Left, screen.Top, taskbar.Left, screen.Bottom);
        }

        // How many app rows fit once everything else in the panel has its room.
        public static int AppRows(int room, int others, int row, int most)
        {
            return Math.Max(0, Math.Min(most, (room - others) / row));
        }

        // The panel's top after a section opens or closes: above the widget it grows upwards, and it stays on screen.
        public static int UnfoldTop(bool above, Rectangle before, int height, Rectangle area)
        {
            int top = above ? before.Bottom - height : before.Top;
            return Math.Max(area.Top, Math.Min(top, area.Bottom - height));
        }

        public static Point Choose(Settings settings, Rectangle allScreens, Rectangle screen, Rectangle taskbar,
                                   bool fullscreen, Size size, int gap)
        {
            // Always keep a gap from the taskbar, and from the bottom edge that reveals a hidden one.
            Rectangle room = Room(screen, taskbar, fullscreen);
            var corner = new Point(room.Right - size.Width - gap, room.Bottom - size.Height - gap);
            Point? chosen = settings.Pinned ?? settings.Free;
            if (!chosen.HasValue) return corner;
            Point point = Keep(chosen.Value, size, allScreens);
            if (!screen.IntersectsWith(new Rectangle(point, size))) return point;
            if (room.Left > screen.Left) point.X = Math.Max(point.X, room.Left + gap);
            if (room.Right < screen.Right) point.X = Math.Min(point.X, corner.X);
            if (room.Top > screen.Top) point.Y = Math.Max(point.Y, room.Top + gap);
            point.Y = Math.Min(point.Y, corner.Y);
            return point;
        }

        // Where a widget goes when it changes size: the edges nearest the screen border stay put.
        public static Point Resize(Rectangle old, Size size, Rectangle screen)
        {
            bool right = old.Left + old.Width / 2 > screen.Left + screen.Width / 2;
            bool bottom = old.Top + old.Height / 2 > screen.Top + screen.Height / 2;
            return new Point(right ? old.Right - size.Width : old.Left, bottom ? old.Bottom - size.Height : old.Top);
        }

        private static Point Keep(Point point, Size size, Rectangle area)
        {
            int x = Math.Max(area.Left, Math.Min(point.X, area.Right - size.Width));
            int y = Math.Max(area.Top, Math.Min(point.Y, area.Bottom - size.Height));
            return new Point(x, y);
        }
    }
}
