using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Text;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Vitals
{
    // The popup: the ten biggest apps, plus this PC's details and the settings folded away until asked for. Closes when it loses focus.
    public sealed class Panel : Form
    {
        private const int PanelWidth = 340, RowHeight = 22, ActionHeight = 26, Rows = 10;
        private const int ChipWidth = 38, ChipsLeft = 328 - 4 * ChipWidth;
        private const int HeaderTop = 38, ListTop = 62, InfoRowHeight = 16;
        private static readonly int[] ColumnRight = { 214, 282, 328 }; // CPU, Memory, GPU
        private static readonly string[] ColumnName = { "CPU", "Memory", "GPU" };
        private static readonly int[] Opacities = { 100, 85, 70, 50 };
        // Menu rows, as indexes into Labels.
        private const int TaskManager = 0, OpacityRow = 1, Mini = 2, Vertical = 3, Lock = 4, ClickThrough = 5,
                          Startup = 6, Reset = 7, Quit = 8, PcSection = 9, SettingsSection = 10;
        private static readonly string[] Labels =
        {
            "Open Task Manager", "Opacity", "Mini", "Vertical", "Lock position",
            "Click-through", "Start with Windows", "Reset position", "Quit Vitals", "This PC", "Settings"
        };

        private readonly Widget widget;
        private readonly Theme theme;
        private readonly Processes processes = new Processes();
        private readonly Timer timer = new Timer();
        private readonly List<KeyValuePair<string, string>> info = SystemInfo.Read();
        private readonly List<KeyValuePair<int, int>> menu = new List<KeyValuePair<int, int>>(); // row id, logical top
        private int open = -1;  // the unfolded section, if any
        private bool above;     // whether the panel sits above the widget
        private int rows = Rows; // how many apps fit on this screen
        private List<Usage> samples = new List<Usage>();
        private SortBy sortBy = SortBy.Memory;
        private int hover = -1;

        public Panel(Widget widget, Theme theme)
        {
            this.widget = widget;
            this.theme = theme;
            Text = "Vitals panel";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            ShowInTaskbar = false;
            TopMost = true;
            DoubleBuffered = true;
            KeyPreview = true;
            AutoScaleMode = AutoScaleMode.None;
            Arrange();
            timer.Interval = 100; // first sample soon after the window appears, then slower
            timer.Tick += delegate
            {
                samples = processes.Sample();
                timer.Interval = timer.Interval == 100 ? 600 : 2000;
                Invalidate();
            };
        }

        public void ShowAbove(Rectangle anchor)
        {
            Rectangle area = Screen.FromRectangle(anchor).WorkingArea;
            int x = Math.Max(area.Left, Math.Min(anchor.Right - Width, area.Right - Width));
            int y = anchor.Top - Height - theme.Px(8);
            above = y >= area.Top;
            if (!above) y = Math.Max(area.Top, Math.Min(anchor.Bottom + theme.Px(8), area.Bottom - Height));
            Location = new Point(x, y);
            if (Widget.AnimationsEnabled()) FadeIn();
            Show();
            SetForegroundWindow(Handle);
            timer.Start();
        }

        private void FadeIn()
        {
            Opacity = 0;
            var fade = new Timer { Interval = 15 };
            fade.Tick += delegate
            {
                Opacity += 0.2;
                if (Opacity < 1) return;
                fade.Dispose();
            };
            FormClosed += delegate { fade.Dispose(); };
            fade.Start();
        }

        private int MenuTop { get { return ListTop + rows * RowHeight + 10; } }

        // Places the menu rows for whichever section is unfolded, listing as many apps as then still fit on the
        // screen, and sizes the panel.
        private void Arrange()
        {
            menu.Clear();
            int y = 0;
            y = AddRow(PcSection, y);
            if (open == PcSection) y += (info.Count + 1) * InfoRowHeight + 6; // one extra row for uptime
            y = AddRow(SettingsSection, y);
            if (open == SettingsSection)
                for (int id = OpacityRow; id <= Reset; id++) y = AddRow(id, y);
            y = AddRow(TaskManager, y);
            y = AddRow(Quit, y);
            y += 6;
            int room = (int)(Screen.FromRectangle(widget.Bounds).WorkingArea.Height / theme.Scale);
            rows = Placement.AppRows(room, ListTop + 10 + y, RowHeight, Rows);
            for (int i = 0; i < menu.Count; i++)
                menu[i] = new KeyValuePair<int, int>(menu[i].Key, menu[i].Value + MenuTop);
            ClientSize = new Size(theme.Px(PanelWidth), theme.Px(MenuTop + y));
        }

        private int AddRow(int id, int y)
        {
            menu.Add(new KeyValuePair<int, int>(id, y));
            return y + ActionHeight;
        }

        private void Unfold(int section)
        {
            Rectangle before = Bounds;
            open = open == section ? -1 : section;
            Arrange();
            Top = Placement.UnfoldTop(above, before, Height, Screen.FromRectangle(before).WorkingArea);
        }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams parameters = base.CreateParams;
                parameters.ExStyle |= 0x80; // tool window: stays out of Alt+Tab
                return parameters;
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Theme.RoundCorners(this);
        }

        protected override void OnDeactivate(EventArgs e)
        {
            base.OnDeactivate(e);
            widget.NoteDismissed();
            if (IsHandleCreated && !Disposing) BeginInvoke(new MethodInvoker(Close));
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Escape) Close();
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            timer.Dispose();
            processes.Dispose();
            base.OnFormClosed(e);
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            int next = RowAt(e.Y);
            if (next == hover) return;
            hover = next;
            Invalidate();
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            int x = (int)(e.X / theme.Scale), y = (int)(e.Y / theme.Scale);
            if (y >= HeaderTop && y < ListTop && x > ColumnRight[0] - 56)
            {
                sortBy = x <= ColumnRight[0] ? SortBy.Cpu : x <= ColumnRight[1] ? SortBy.Memory : SortBy.Gpu;
                Invalidate();
                return;
            }
            int row = RowAt(e.Y);
            switch (row)
            {
                case PcSection:
                case SettingsSection: Unfold(row); break;
                case TaskManager: OpenTaskManager(); return;
                case OpacityRow:
                    if (x < ChipsLeft || x >= ChipsLeft + Opacities.Length * ChipWidth) return;
                    widget.OpacityPercent = Opacities[(x - ChipsLeft) / ChipWidth];
                    break;
                case Mini: widget.Mini = !widget.Mini; break;
                case Vertical: widget.Vertical = !widget.Vertical; break;
                case Lock: widget.Locked = !widget.Locked; break;
                case ClickThrough: widget.ClickThrough = !widget.ClickThrough; break;
                case Startup: widget.StartsWithWindows = !widget.StartsWithWindows; break;
                case Reset: widget.ResetPosition(); break;
                case Quit: widget.Close(); return;
                default: return;
            }
            Invalidate();
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            g.Clear(theme.Back);
            DrawHeader(g);
            DrawApps(g);
            DrawMenu(g);
        }

        private void DrawHeader(Graphics g)
        {
            Draw(g, "Vitals", theme.Strong, theme.Text, 12, 12);
            Reading reading = widget.Latest;
            if (reading.GpuMemoryUsedMb.HasValue && reading.GpuMemoryTotalMb.HasValue)
                DrawRight(g, "Video memory " + Gigabytes(reading.GpuMemoryUsedMb.Value / 1024.0) + " / "
                    + Gigabytes(reading.GpuMemoryTotalMb.Value / 1024.0) + " GB", theme.Small, theme.Dim, 328, 13);
            Line(g, HeaderTop - 4);
        }

        private void DrawApps(Graphics g)
        {
            Draw(g, "Top apps", theme.Small, theme.Dim, 12, HeaderTop + 3);
            for (int i = 0; i < ColumnName.Length; i++)
                DrawRight(g, ColumnName[i], theme.Small, i == (int)sortBy ? theme.Accent : theme.Dim, ColumnRight[i], HeaderTop + 3);

            List<Usage> top = Ranking.Top(samples, sortBy, rows);
            for (int i = 0; i < top.Count; i++)
            {
                Usage usage = top[i];
                int y = ListTop + i * RowHeight;
                string name = Processes.Describe(usage) + (usage.Count > 1 ? " (" + usage.Count + ")" : "");
                var box = new Rectangle(theme.Px(12), theme.Px(y), theme.Px(160), theme.Px(RowHeight));
                TextRenderer.DrawText(g, name, theme.Body, box, theme.Text,
                    TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
                DrawRight(g, usage.Cpu.ToString("0.0", CultureInfo.InvariantCulture) + "%", theme.Body, theme.Text, ColumnRight[0], y);
                double mb = usage.Memory / (1024.0 * 1024);
                string memory = mb >= 1024 ? Gigabytes(mb / 1024) + " GB" : Math.Round(mb) + " MB";
                DrawRight(g, memory, theme.Body, theme.Text, ColumnRight[1], y);
                DrawRight(g, Math.Round(usage.Gpu) + "%", theme.Body, theme.Text, ColumnRight[2], y);
            }
        }

        private void DrawInfoRow(Graphics g, int y, string label, string value)
        {
            Draw(g, label, theme.Small, theme.Dim, 24, y);
            var box = new Rectangle(theme.Px(100), theme.Px(y), theme.Px(328 - 100), theme.Px(InfoRowHeight));
            TextRenderer.DrawText(g, value, theme.Small, box, theme.Text,
                TextFormatFlags.Right | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
        }

        private void DrawMenu(Graphics g)
        {
            Line(g, MenuTop - 5);
            foreach (KeyValuePair<int, int> row in menu)
            {
                int id = row.Key, y = row.Value;
                if (id == hover)
                    using (var brush = new SolidBrush(theme.Hover))
                        g.FillRectangle(brush, theme.Px(4), theme.Px(y), theme.Px(PanelWidth - 8), theme.Px(ActionHeight));
                bool section = id == PcSection || id == SettingsSection;
                bool inside = id >= OpacityRow && id <= Reset;
                Draw(g, Labels[id], theme.Body, theme.Text, inside ? 24 : 12, y + 5);
                if (section) DrawRight(g, open == id ? "▾" : "▸", theme.Body, theme.Dim, 328, y + 5);
                if (id == TaskManager) DrawRight(g, "↗", theme.Body, theme.Dim, 328, y + 5);
                if (id == OpacityRow) DrawOpacities(g, y + 5);
                if (IsOn(id)) DrawRight(g, "✓", theme.Strong, theme.Accent, 328, y + 5);
                if (id == PcSection && open == PcSection) DrawInfo(g, y + ActionHeight);
            }
        }

        private void DrawInfo(Graphics g, int top)
        {
            for (int i = 0; i < info.Count; i++) DrawInfoRow(g, top + i * InfoRowHeight, info[i].Key, info[i].Value);
            DrawInfoRow(g, top + info.Count * InfoRowHeight, "Running for", SystemInfo.Uptime());
        }

        private void DrawOpacities(Graphics g, int y)
        {
            for (int i = 0; i < Opacities.Length; i++)
            {
                bool chosen = widget.OpacityPercent == Opacities[i];
                DrawRight(g, Opacities[i] + "%", chosen ? theme.Strong : theme.Body,
                          chosen ? theme.Accent : theme.Dim, ChipsLeft + (i + 1) * ChipWidth, y);
            }
        }

        private bool IsOn(int action)
        {
            switch (action)
            {
                case Mini: return widget.Mini;
                case Vertical: return widget.Vertical;
                case Lock: return widget.Locked;
                case ClickThrough: return widget.ClickThrough;
                case Startup: return widget.StartsWithWindows;
                default: return false;
            }
        }

        private int RowAt(int pixelY)
        {
            foreach (KeyValuePair<int, int> row in menu)
                if (pixelY >= theme.Px(row.Value) && pixelY < theme.Px(row.Value + ActionHeight)) return row.Key;
            return -1;
        }

        private void OpenTaskManager()
        {
            // Full path, so a planted Taskmgr.exe cannot be picked up instead.
            try { Process.Start(Path.Combine(Environment.SystemDirectory, "Taskmgr.exe")); }
            catch (System.ComponentModel.Win32Exception) { return; } // the user declined the elevation prompt
            Close();
        }

        private void Line(Graphics g, int y)
        {
            using (var pen = new Pen(theme.Line)) g.DrawLine(pen, theme.Px(8), theme.Px(y), theme.Px(PanelWidth - 8), theme.Px(y));
        }

        private void Draw(Graphics g, string text, Font font, Color color, int x, int y)
        {
            TextRenderer.DrawText(g, text, font, new Point(theme.Px(x), theme.Px(y)), color, TextFormatFlags.NoPadding);
        }

        private void DrawRight(Graphics g, string text, Font font, Color color, int right, int y)
        {
            Size size = TextRenderer.MeasureText(g, text, font, Size.Empty, TextFormatFlags.NoPadding);
            TextRenderer.DrawText(g, text, font, new Point(theme.Px(right) - size.Width, theme.Px(y)), color, TextFormatFlags.NoPadding);
        }

        private static string Gigabytes(double value) { return value.ToString("0.0", CultureInfo.InvariantCulture); }

        [DllImport("user32.dll")]
        private static extern bool SetForegroundWindow(IntPtr window);
    }
}
