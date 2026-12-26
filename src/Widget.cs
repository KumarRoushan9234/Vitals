using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
using Microsoft.Win32;

namespace Vitals
{
    // The widget window: start-up, readings, hiding and closing.
    public sealed partial class Widget : Form
    {
        private const int WsExTransparent = 0x20;
        private const int WsExToolWindow = 0x80;
        private const int WsExNoActivate = 0x08000000;
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string RunName = "Vitals";
        // Logical pixels. A cell is one of CPU, GPU, RAM; the button column holds minimise and close.
        private const int CellWidth = 74, CellHeight = 36, ButtonWidth = 16;
        private const int MiniCellWidth = 26, MiniCellHeight = 20;
        private const int MiniGripLength = 12; // extra length of the mini widget while it is click-through
        private const int SameClickMs = 500; // a tray click this soon after losing focus is what closed the popup
        private const int TopmostTicks = 4; // placement ticks between re-asserting topmost
        private const int GlideMs = 300, MorphMs = 160, FrameMs = 33, PulseFrameMs = 100;

        private readonly string settingsPath = Path.Combine(Application.StartupPath, "settings.txt");
        private readonly Sensors sensors = new Sensors();
        private readonly Settings settings;
        private readonly Theme theme;
        private readonly NotifyIcon tray = new NotifyIcon();
        private readonly Timer readTimer = new Timer();
        private readonly Timer placeTimer = new Timer();
        private readonly Timer frameTimer = new Timer();
        // Set by a second Vitals, of either version, to ask this one to show its widget again.
        private readonly System.Threading.EventWaitHandle showRequest =
            new System.Threading.EventWaitHandle(false, System.Threading.EventResetMode.AutoReset, "Vitals.Show");
        private bool toldHidden; // whether the "still running" note has been shown
        private readonly Timer reachTimer = new Timer(); // watches for the pointer on the grip while click-through
        private bool passThrough; // whether the mouse goes straight through right now
        private readonly Stopwatch glide = new Stopwatch();
        private readonly Stopwatch morph = new Stopwatch();
        private readonly Stopwatch dismissed = new Stopwatch(); // since the popup last closed by losing focus
        // Per cell: how full the level bar is and how hot it looks, gliding from "from" to "to".
        private readonly double[] levelFrom = new double[3], levelTo = new double[3];
        private readonly double[] heatFrom = new double[3], heatTo = new double[3];
        private Rectangle morphFrom, morphTo;
        private Panel panel;
        private Note note;
        private Reading reading;
        private Point? dragOffset;
        private IntPtr focusBeforeDrag;
        private bool dragged;
        private bool panelWasOpen;
        private bool hovered;
        private string shown = "";
        private int ticks;

        public Widget()
        {
            settings = LoadSettings();
            passThrough = settings.ClickThrough;
            using (Graphics graphics = CreateGraphics()) theme = new Theme(graphics.DpiX / 96f);

            Text = "Vitals";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            ShowInTaskbar = false;
            TopMost = true;
            DoubleBuffered = true;
            AutoScaleMode = AutoScaleMode.None;
            ApplyLook();

            using (Stream icon = typeof(Widget).Assembly.GetManifestResourceStream("vitals.ico"))
                tray.Icon = new Icon(icon, SystemInformation.SmallIconSize);
            tray.Text = "Vitals";
            tray.Visible = true;
            tray.MouseUp += delegate(object sender, MouseEventArgs e) { TrayClick(e.Button); };

            SystemEvents.UserPreferenceChanged += OnPreferenceChanged;
            readTimer.Interval = 2000;
            readTimer.Tick += delegate { ReadSensors(); };
            readTimer.Start();
            placeTimer.Interval = 250;
            placeTimer.Tick += delegate
            {
                if (showRequest.WaitOne(0)) Reveal();
                if (!Hidden) Reposition();
            };
            placeTimer.Start();
            frameTimer.Tick += delegate { Frame(); };
            reachTimer.Interval = 100;
            reachTimer.Tick += delegate { FollowPointer(Cursor.Position); };
            reachTimer.Enabled = settings.ClickThrough;

            ReadSensors();
            Place(true);
        }

        public Reading Latest { get { return reading; } }

        // Tucked away with the cross; Vitals is still running.
        public bool Hidden { get; private set; }

        // Takes the widget off the screen. The tray icon, or opening Vitals again, brings it back.
        public void Conceal()
        {
            if (panel != null) panel.Close();
            Hidden = true;
            hovered = false;
            dragOffset = null;
            readTimer.Stop(); // nothing to read for while nobody is looking
            frameTimer.Stop();
            glide.Reset();
            morph.Reset();
            Hide();
            if (toldHidden) return;
            toldHidden = true;
            note = new Note(theme, Reveal);
            note.FormClosed += delegate { note = null; };
            note.ShowAt(Bounds);
        }

        public void Reveal()
        {
            if (!Hidden) return;
            Hidden = false;
            if (note != null) note.Close();
            ReadSensors();
            ClientSize = PixelSize(); // hiding mid-resize leaves the window between sizes
            Place(true);
            readTimer.Start();
            Show();
            Invalidate();
        }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams parameters = base.CreateParams;
                parameters.ExStyle |= WsExToolWindow | WsExNoActivate;
                if (passThrough) parameters.ExStyle |= WsExTransparent;
                return parameters;
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            Theme.RoundCorners(this);
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            SystemEvents.UserPreferenceChanged -= OnPreferenceChanged; // a static event would keep us alive
            frameTimer.Stop();
            reachTimer.Stop();
            if (note != null) note.Close();
            tray.Visible = false;
            tray.Dispose();
            base.OnFormClosed(e);
        }

        private void ReadSensors()
        {
            reading = sensors.Read();
            string next = string.Join("|", Percent(reading.CpuPercent), Speed(), Percent(reading.GpuPercent),
                                      Degrees(reading.GpuTemp), Percent(reading.RamPercent), Used());
            if (next == shown) return; // nothing on screen would change
            shown = next;
            Aim();
            Invalidate();
        }

        private void OnPreferenceChanged(object sender, UserPreferenceChangedEventArgs e)
        {
            theme.Reload();
            Invalidate();
        }

        private Settings LoadSettings()
        {
            try { return Settings.Parse(File.ReadAllText(settingsPath)); }
            catch (IOException) { return new Settings(); }
            catch (UnauthorizedAccessException) { return new Settings(); }
        }

        private void SaveSettings()
        {
            // Written beside the old file and swapped in, so a crash part way cannot lose the settings.
            string fresh = settingsPath + ".new";
            try
            {
                File.WriteAllText(fresh, settings.Serialize());
                if (File.Exists(settingsPath)) File.Replace(fresh, settingsPath, null);
                else File.Move(fresh, settingsPath);
            }
            catch (IOException error) { ReportSaveError(error.Message); }
            catch (UnauthorizedAccessException error) { ReportSaveError(error.Message); }
        }

        private void ReportSaveError(string message)
        {
            tray.ShowBalloonTip(3000, "Vitals could not save settings", message, ToolTipIcon.Warning);
        }
    }
}
