using System;
using System.Collections.Generic;

namespace VitalsSetup
{
    // "Start with Windows" is on unless the user has turned it off, here or in the app. The choice lives in
    // the app's settings file as startup=0, so an update does not switch it back on.
    public static class Choice
    {
        private const string Off = "startup=0";
        private const string On = "startup=1";

        public static bool WantsStartup(string settings)
        {
            foreach (string line in settings.Split('\n'))
                if (line.Trim() == Off) return false;
            return true;
        }

        public static string Record(string settings, bool startWithWindows)
        {
            var lines = new List<string>();
            foreach (string line in settings.Split('\n'))
                if (line.Trim().Length > 0 && !line.StartsWith("startup=", StringComparison.Ordinal)) lines.Add(line.Trim());
            lines.Add(startWithWindows ? On : Off);
            return string.Join("\n", lines.ToArray()) + "\n";
        }
    }
}
