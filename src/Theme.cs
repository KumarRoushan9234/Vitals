using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Microsoft.Win32;

namespace Vitals
{
    // Colors, fonts and scaling shared by the widget and the panel.
    public sealed class Theme
    {
        public readonly float Scale;
        public readonly Font Small;
        public readonly Font Body;
        public readonly Font Strong;
        public readonly Color Accent = Color.FromArgb(32, 178, 140);
        public readonly Color Warm = Color.FromArgb(214, 140, 20);
        public readonly Color Hot = Color.FromArgb(232, 72, 72);
        public Color Back, Text, Dim, Hover, Line;
        public Color HeatBack, HotText; // what a cell turns into at full heat

        public Theme(float scale)
        {
            Scale = scale;
            Small = new Font("Segoe UI", 11 * scale, FontStyle.Regular, GraphicsUnit.Pixel);
            Body = new Font("Segoe UI", 12 * scale, FontStyle.Regular, GraphicsUnit.Pixel);
            Strong = new Font("Segoe UI Semibold", 12 * scale, FontStyle.Regular, GraphicsUnit.Pixel);
            Reload();
        }

        // Follows the Windows light or dark setting.
        public void Reload()
        {
            bool light;
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"))
                light = key != null && Convert.ToInt32(key.GetValue("SystemUsesLightTheme", 0)) == 1;
            Back = light ? Color.FromArgb(246, 246, 246) : Color.FromArgb(32, 32, 32);
            Text = light ? Color.FromArgb(20, 20, 20) : Color.FromArgb(240, 240, 240);
            Dim = light ? Color.FromArgb(105, 105, 105) : Color.FromArgb(150, 150, 150);
            Hover = light ? Color.FromArgb(230, 230, 230) : Color.FromArgb(52, 52, 52);
            HeatBack = light ? Color.FromArgb(240, 140, 130) : Color.FromArgb(128, 22, 22);
            HotText = light ? Color.FromArgb(70, 0, 0) : Color.FromArgb(255, 222, 210);
            Line = light ? Color.FromArgb(220, 220, 220) : Color.FromArgb(58, 58, 58);
        }

        public int Px(int logical) { return (int)Math.Round(logical * Scale); }

        public static void RoundCorners(Form form)
        {
            int round = 2; // DWMWCP_ROUND; ignored before Windows 11
            DwmSetWindowAttribute(form.Handle, 33, ref round, sizeof(int));
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);
    }
}
