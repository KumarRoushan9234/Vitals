using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace VitalsSetup
{
    // The setup window: logo, name, optional switches and one button. Real controls, so keyboard works.
    internal sealed class Window : Form
    {
        internal static readonly Color Back = Color.FromArgb(24, 24, 26);
        internal static readonly Color Ink = Color.FromArgb(242, 242, 242);
        internal static readonly Color Dim = Color.FromArgb(140, 140, 146);
        internal static readonly Color Accent = Color.FromArgb(32, 208, 160);

        private readonly float scale;
        private readonly Image logo;
        private readonly Label status;
        private readonly PillButton button;
        private readonly Switch[] switches;

        // action receives the switch states and returns the text to show once it has worked.
        public Window(string buttonText, string[] options, bool[] defaults, Func<bool[], string> action)
        {
            using (Graphics graphics = CreateGraphics()) scale = graphics.DpiX / 96f;
            using (Stream stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("vitals.png"))
                logo = new Bitmap(Image.FromStream(stream));

            Text = "Vitals Setup";
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.CenterScreen;
            AutoScaleMode = AutoScaleMode.None;
            BackColor = Back;
            DoubleBuffered = true;
            KeyPreview = true;
            ClientSize = new Size(Px(340), Px(360));

            var close = new CloseButton { Bounds = Box(300, 10, 30, 30), TabIndex = 9 };
            close.Click += delegate { Close(); };
            Controls.Add(close);

            switches = new Switch[options.Length];
            for (int i = 0; i < options.Length; i++)
            {
                switches[i] = new Switch(scale) { Text = options[i], Checked = defaults[i], Bounds = Box(32, 196 + 36 * i, 276, 28), TabIndex = i + 1 };
                Controls.Add(switches[i]);
            }

            status = new Label { Bounds = Box(20, 196, 300, 56), TextAlign = ContentAlignment.MiddleCenter, ForeColor = Dim,
                                 Font = new Font("Segoe UI", 13 * scale, GraphicsUnit.Pixel), Visible = false };
            Controls.Add(status);

            button = new PillButton { Text = buttonText, Bounds = Box(32, 292, 276, 42), TabIndex = 0,
                                      Font = new Font("Segoe UI Semibold", 14 * scale, GraphicsUnit.Pixel) };
            bool finished = false;
            button.Click += delegate
            {
                if (finished) { Close(); return; }
                var states = new bool[switches.Length];
                for (int i = 0; i < states.Length; i++) states[i] = switches[i].Checked;
                try { status.Text = action(states); status.ForeColor = Accent; }
                catch (IOException error) { ShowError(error.Message); return; }
                catch (UnauthorizedAccessException error) { ShowError(error.Message); return; }
                finished = true;
                foreach (Switch option in switches) option.Visible = false;
                status.Visible = true;
                button.Text = "Done";
            };
            Controls.Add(button);
            AcceptButton = button;
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            int round = 2; // DWMWCP_ROUND; ignored before Windows 11
            DwmSetWindowAttribute(Handle, 33, ref round, sizeof(int));
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
            g.DrawImage(logo, Box(130, 40, 80, 80));
            using (var name = new Font("Segoe UI Semibold", 26 * scale, GraphicsUnit.Pixel))
            using (var version = new Font("Segoe UI", 12 * scale, GraphicsUnit.Pixel))
            {
                TextFormatFlags centre = TextFormatFlags.HorizontalCenter;
                TextRenderer.DrawText(g, "Vitals", name, Box(0, 128, 340, 36), Ink, centre);
                TextRenderer.DrawText(g, "1.0", version, Box(0, 164, 340, 18), Dim, centre);
            }
        }

        // No title bar, so the background drags the window.
        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) return;
            ReleaseCapture();
            SendMessage(Handle, 0xA1, new IntPtr(2), IntPtr.Zero); // WM_NCLBUTTONDOWN on the caption
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Escape) Close();
        }

        private void ShowError(string message)
        {
            foreach (Switch option in switches) option.Visible = false;
            status.ForeColor = Color.FromArgb(232, 72, 72);
            status.Text = message;
            status.Visible = true;
        }

        private int Px(int logical) { return (int)Math.Round(logical * scale); }

        private Rectangle Box(int x, int y, int width, int height)
        {
            return new Rectangle(Px(x), Px(y), Px(width), Px(height));
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

        [DllImport("user32.dll")]
        private static extern bool ReleaseCapture();

        [DllImport("user32.dll")]
        private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
    }

    internal static class Shapes
    {
        public static GraphicsPath Pill(RectangleF box)
        {
            float d = box.Height - 1;
            var path = new GraphicsPath();
            path.AddArc(box.X, box.Y, d, d, 90, 180);
            path.AddArc(box.Right - d - 1, box.Y, d, d, 270, 180);
            path.CloseFigure();
            return path;
        }
    }

    internal sealed class PillButton : Button
    {
        private bool hover;

        public PillButton() { SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true); }

        protected override void OnMouseEnter(EventArgs e) { hover = true; Invalidate(); base.OnMouseEnter(e); }

        protected override void OnMouseLeave(EventArgs e) { hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(Window.Back);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            using (GraphicsPath path = Shapes.Pill(ClientRectangle))
            using (var fill = new SolidBrush(hover || Focused ? ControlPaint.Light(Window.Accent, 0.4f) : Window.Accent))
                g.FillPath(fill, path);
            TextRenderer.DrawText(g, Text, Font, ClientRectangle, Window.Back,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter);
        }
    }

    internal sealed class CloseButton : Button
    {
        public CloseButton()
        {
            Text = "✕";
            AccessibleName = "Close";
            FlatStyle = FlatStyle.Flat;
            FlatAppearance.BorderSize = 0;
            FlatAppearance.MouseOverBackColor = Color.FromArgb(52, 52, 56);
            BackColor = Window.Back;
            ForeColor = Window.Dim;
        }
    }

    // A check box drawn as an on/off switch.
    internal sealed class Switch : CheckBox
    {
        private readonly float scale;

        public Switch(float scale)
        {
            this.scale = scale;
            Font = new Font("Segoe UI", 14 * scale, GraphicsUnit.Pixel);
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(Window.Back);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            TextRenderer.DrawText(g, Text, Font, ClientRectangle, Focused ? Color.White : Window.Ink, TextFormatFlags.VerticalCenter);

            float width = 40 * scale, height = 22 * scale, inset = 3 * scale;
            var track = new RectangleF(Width - width - 1, (Height - height) / 2, width, height);
            using (GraphicsPath path = Shapes.Pill(track))
            using (var fill = new SolidBrush(Checked ? Window.Accent : Color.FromArgb(70, 70, 76)))
                g.FillPath(fill, path);
            float knob = height - 2 * inset;
            float x = Checked ? track.Right - knob - inset : track.X + inset;
            using (var white = new SolidBrush(Color.White)) g.FillEllipse(white, x, track.Y + inset, knob, knob);
        }
    }
}
