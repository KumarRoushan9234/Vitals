using System;
using System.Drawing;

namespace Vitals
{
    // How hot something is, and how values glide from one reading to the next. No drawing here.
    public static class Look
    {
        public const double PulseFrom = 0.9;

        // 0 is calm, 1 is as hot as it gets. Whichever of load and temperature is worse wins.
        public static double Heat(int? load, int calmLoad, int? temp)
        {
            return Math.Max(Ramp(load, calmLoad, 95), Ramp(temp, 60, 90));
        }

        public static double Ramp(int? value, int from, int to)
        {
            if (!value.HasValue) return 0;
            return Math.Max(0, Math.Min(1, (value.Value - from) / (double)(to - from)));
        }

        public static Color Mix(Color from, Color to, double amount)
        {
            double t = Math.Max(0, Math.Min(1, amount));
            return Color.FromArgb((int)Math.Round(from.R + (to.R - from.R) * t),
                                  (int)Math.Round(from.G + (to.G - from.G) * t),
                                  (int)Math.Round(from.B + (to.B - from.B) * t));
        }

        // Ease-out position between two values; progress runs from 0 to 1.
        public static double Glide(double from, double to, double progress)
        {
            double left = 1 - Math.Max(0, Math.Min(1, progress));
            return to + (from - to) * left * left * left;
        }
    }
}
