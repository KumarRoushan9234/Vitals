using System;
using System.Drawing;
using System.Drawing.Text;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Vitals
{
    // Sizes, painting and animation.
    public sealed partial class Widget
    {
        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            g.Clear(theme.Back);
            DrawCell(g, 0, "CPU", Percent(reading.CpuPercent), Speed());
            DrawCell(g, 1, "GPU", Percent(reading.GpuPercent), Degrees(reading.GpuTemp));
            DrawCell(g, 2, "RAM", Percent(reading.RamPercent), Used());
            if (ClickThrough)
                TextRenderer.DrawText(g, "⋯", theme.Strong, GripArea, theme.Dim,
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
            if (!hovered || Mini || ClickThrough) return;
            TextRenderer.DrawText(g, "✕", theme.Small, new Point(CloseArea.X + theme.Px(2), CloseArea.Y + theme.Px(2)), theme.Dim);
            TextRenderer.DrawText(g, "–", theme.Small, new Point(MinimiseArea.X + theme.Px(2), MinimiseArea.Y + theme.Px(1)), theme.Dim);
        }

        private Size LogicalSize()
        {
            int grip = settings.ClickThrough ? MiniGripLength : 0;
            if (settings.Mini)
                return settings.Vertical ? new Size(MiniCellWidth, 3 * MiniCellHeight + grip)
                                         : new Size(3 * MiniCellWidth + grip, MiniCellHeight);
            return settings.Vertical
                ? new Size(CellWidth + 8 + ButtonWidth, 3 * CellHeight)
                : new Size(3 * CellWidth + 8 + ButtonWidth, CellHeight);
        }

        private Size PixelSize()
        {
            Size size = LogicalSize();
            return new Size(theme.Px(size.Width), theme.Px(size.Height));
        }

        private void Run(int interval)
        {
            frameTimer.Interval = interval;
            frameTimer.Start();
        }

        private void Frame()
        {
            if (morph.IsRunning)
            {
                double done = Math.Min(1, morph.Elapsed.TotalMilliseconds / MorphMs);
                Func<int, int, int> step = delegate(int a, int b) { return (int)Math.Round(Look.Glide(a, b, done)); };
                Bounds = new Rectangle(step(morphFrom.X, morphTo.X), step(morphFrom.Y, morphTo.Y),
                                       step(morphFrom.Width, morphTo.Width), step(morphFrom.Height, morphTo.Height));
                if (done >= 1)
                {
                    morph.Reset();
                    Place(true);
                }
            }
            if (glide.IsRunning && glide.ElapsedMilliseconds >= GlideMs) glide.Reset();
            Invalidate();
            if (morph.IsRunning || glide.IsRunning) return;
            // Nothing is moving. Keep ticking slowly only while something is hot enough to pulse.
            if (Pulsing()) Run(PulseFrameMs);
            else frameTimer.Stop();
        }

        private bool Pulsing()
        {
            return AnimationsEnabled() && Math.Max(heatTo[0], Math.Max(heatTo[1], heatTo[2])) >= Look.PulseFrom;
        }

        private double Progress() { return glide.IsRunning ? glide.Elapsed.TotalMilliseconds / GlideMs : 1; }

        private void DrawCell(Graphics g, int index, string label, string top, string bottom)
        {
            bool mini = settings.Mini;
            int width = mini ? MiniCellWidth : CellWidth, height = mini ? MiniCellHeight : CellHeight;
            int left = settings.Vertical ? 0 : index * width + (mini ? 0 : 4);
            int y = settings.Vertical ? index * height : 0;
            double level = Look.Glide(levelFrom[index], levelTo[index], Progress());
            double heat = Look.Glide(heatFrom[index], heatTo[index], Progress());
            double beat = heat >= Look.PulseFrom && AnimationsEnabled()
                ? 0.8 + 0.2 * Math.Sin(Environment.TickCount / 250.0) : 1;

            // The hotter it gets, the darker and redder the cell.
            var cell = new Rectangle(theme.Px(left), theme.Px(y), theme.Px(width), theme.Px(height));
            if (settings.Vertical && !mini) cell.Width = theme.Px(width + 8);
            Color back = Look.Mix(theme.Back, theme.HeatBack, heat * beat);
            using (var brush = new SolidBrush(back)) g.FillRectangle(brush, cell);
            using (var brush = new SolidBrush(LevelColor(heat)))
                g.FillRectangle(brush, cell.X + theme.Px(2), cell.Bottom - theme.Px(2),
                                (int)Math.Round((cell.Width - theme.Px(4)) * level), theme.Px(2));

            Color text = Look.Mix(theme.Text, theme.HotText, heat);
            TextFormatFlags flags = TextFormatFlags.NoPadding;
            if (mini)
            {
                TextRenderer.DrawText(g, top.TrimEnd('%'), theme.Strong, cell, text,
                    flags | TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter);
                return;
            }
            int x = left + 4; // the value column starts 24 further right
            TextRenderer.DrawText(g, label, theme.Small, new Point(theme.Px(x), theme.Px(y + 3)),
                                  Look.Mix(theme.Dim, theme.HotText, heat), flags);
            TextRenderer.DrawText(g, top, theme.Strong, new Point(theme.Px(x + 24), theme.Px(y + 2)), text, flags);
            TextRenderer.DrawText(g, bottom, theme.Strong, new Point(theme.Px(x + 24), theme.Px(y + 17)), text, flags);
        }

        private Color LevelColor(double heat)
        {
            return heat < 0.5 ? Look.Mix(theme.Accent, theme.Warm, heat * 2) : Look.Mix(theme.Warm, theme.Hot, heat * 2 - 1);
        }

        private string Speed()
        {
            return reading.CpuGhz.HasValue ? reading.CpuGhz.Value.ToString("0.0", CultureInfo.InvariantCulture) + " GHz" : "—";
        }

        private string Used()
        {
            return reading.RamUsedGb.HasValue
                ? reading.RamUsedGb.Value.ToString("0.0", CultureInfo.InvariantCulture) + " GB" : "—";
        }

        private static string Percent(int? value) { return value.HasValue ? value.Value + "%" : "—"; }

        private static string Degrees(int? value) { return value.HasValue ? value.Value + "°C" : "—"; }

        // Points the level bars and heat at the new reading; small changes snap, bigger ones glide.
        private void Aim()
        {
            int?[] load = { reading.CpuPercent, reading.GpuPercent, reading.RamPercent };
            double[] level = new double[3];
            double[] heat =
            {
                Look.Heat(load[0], 50, null), Look.Heat(load[1], 50, reading.GpuTemp),
                Look.Heat(load[2], 60, null)
            };
            double change = 0;
            for (int i = 0; i < 3; i++)
            {
                level[i] = (load[i] ?? 0) / 100.0;
                levelFrom[i] = Look.Glide(levelFrom[i], levelTo[i], Progress());
                heatFrom[i] = Look.Glide(heatFrom[i], heatTo[i], Progress());
                change = Math.Max(change, Math.Max(Math.Abs(level[i] - levelFrom[i]), Math.Abs(heat[i] - heatFrom[i])));
            }
            Array.Copy(level, levelTo, 3);
            Array.Copy(heat, heatTo, 3);
            glide.Reset();
            if (!Visible || !AnimationsEnabled()) return;
            if (change >= 0.03)
            {
                glide.Start();
                Run(FrameMs);
            }
            else if (Pulsing()) Run(PulseFrameMs);
        }

        // Follows the Windows "Animation effects" setting.
        public static bool AnimationsEnabled()
        {
            bool enabled = true;
            SystemParametersInfo(0x1042, 0, ref enabled, 0);
            return enabled;
        }

        [DllImport("user32.dll")]
        private static extern bool SystemParametersInfo(uint action, uint param, ref bool value, uint flags);
    }
}
