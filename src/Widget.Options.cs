using System;
using System.Drawing;
using System.Windows.Forms;
using Microsoft.Win32;

namespace Vitals
{
    // The settings the popup changes.
    public sealed partial class Widget
    {
        public bool ClickThrough
        {
            get { return settings.ClickThrough; }
            set
            {
                settings.ClickThrough = value;
                PassThrough(value);
                reachTimer.Enabled = value;
                Reshape(); // the mini widget grows or loses its grip
            }
        }

        public bool Vertical
        {
            get { return settings.Vertical; }
            set
            {
                settings.Vertical = value;
                Reshape();
            }
        }

        public bool Mini
        {
            get { return settings.Mini; }
            set
            {
                settings.Mini = value;
                Reshape();
            }
        }

        public int OpacityPercent
        {
            get { return settings.Opacity; }
            set
            {
                settings.Opacity = value;
                SaveSettings();
                Opacity = Alpha();
            }
        }

        public bool Locked
        {
            get { return settings.Pinned.HasValue; }
            set
            {
                settings.Pinned = value ? (Point?)Location : null;
                SaveSettings();
                Place(true);
            }
        }

        public bool StartsWithWindows
        {
            get
            {
                using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey))
                    return key != null && key.GetValue(RunName) != null;
            }
            set
            {
                using (RegistryKey key = Registry.CurrentUser.CreateSubKey(RunKey))
                {
                    if (value) key.SetValue(RunName, "\"" + Application.ExecutablePath + "\"");
                    else key.DeleteValue(RunName, false);
                }
                settings.Startup = value; // remembered, so an update leaves it alone
                SaveSettings();
            }
        }

        public void ResetPosition()
        {
            settings.Free = null;
            settings.Pinned = null;
            SaveSettings();
            Place(true);
        }

        // Stays just under 1: click-through only works on a layered window.
        private double Alpha() { return Math.Min(settings.Opacity, 99) / 100.0; }

        private void ApplyLook()
        {
            ClientSize = PixelSize();
            Opacity = Alpha();
        }
    }
}
