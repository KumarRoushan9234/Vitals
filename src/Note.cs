using System;
using System.Drawing;
using System.Drawing.Text;
using System.Windows.Forms;

namespace Vitals
{
    // The small "still running" note that takes the widget's place for a moment. Clicking it brings the widget back.
    public sealed class Note : Form
    {
        private const int NoteWidth = 172, NoteHeight = 28, HoldMs = 2500, StepMs = 30;
        private const double Step = 0.15;

        private readonly Theme theme;
        private readonly Timer timer = new Timer();
        private int shownFor;

        public Note(Theme theme, Action clicked)
        {
            this.theme = theme;
            Text = "Vitals note";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            ShowInTaskbar = false;
            TopMost = true;
            DoubleBuffered = true;
            AutoScaleMode = AutoScaleMode.None;
            Cursor = Cursors.Hand;
            ClientSize = new Size(theme.Px(NoteWidth), theme.Px(NoteHeight));
            MouseUp += delegate { clicked(); };
            timer.Interval = StepMs;
            timer.Tick += delegate { Advance(); };
        }

        // Sits where the widget's bottom right corner was.
        public void ShowAt(Rectangle widget)
        {
            Rectangle screen = Screen.FromRectangle(widget).Bounds;
            Location = new Point(Math.Max(screen.Left, Math.Min(widget.Right - Width, screen.Right - Width)),
                                 Math.Max(screen.Top, widget.Bottom - Height));
            Opacity = Widget.AnimationsEnabled() ? 0 : 1;
            Show();
            timer.Start();
        }

        private void Advance()
        {
            shownFor += StepMs;
            bool animate = Widget.AnimationsEnabled();
            if (shownFor < HoldMs)
            {
                if (Opacity < 1) Opacity = Math.Min(1, Opacity + Step);
            }
            else if (animate && Opacity > Step) Opacity -= Step;
            else Close();
        }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams parameters = base.CreateParams;
                parameters.ExStyle |= 0x80 | 0x08000000; // tool window, never takes focus
                return parameters;
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Theme.RoundCorners(this);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            g.Clear(theme.Back);
            const TextFormatFlags Middle = TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding;
            TextRenderer.DrawText(g, "●", theme.Small, new Rectangle(theme.Px(12), 0, theme.Px(14), Height), theme.Accent, Middle);
            TextRenderer.DrawText(g, "Still running in the tray", theme.Body,
                                  new Rectangle(theme.Px(28), 0, Width - theme.Px(28), Height), theme.Text, Middle);
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            timer.Dispose();
            base.OnFormClosed(e);
        }
    }
}
