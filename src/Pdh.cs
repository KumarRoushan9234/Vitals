using System;
using System.Runtime.InteropServices;

namespace Vitals
{
    // Windows performance counters.
    internal static class Pdh
    {
        public const uint FormatDouble = 0x200;
        public const uint NoCap100 = 0x8000; // turbo speeds read above 100%

        [StructLayout(LayoutKind.Sequential)]
        public struct Value
        {
            public uint Status;
            public double Number;
        }

        [DllImport("pdh.dll", CharSet = CharSet.Unicode, EntryPoint = "PdhOpenQueryW")]
        public static extern int OpenQuery(string source, IntPtr userData, out IntPtr query);

        [DllImport("pdh.dll", CharSet = CharSet.Unicode, EntryPoint = "PdhAddEnglishCounterW")]
        public static extern int AddEnglishCounter(IntPtr query, string path, IntPtr userData, out IntPtr counter);

        [DllImport("pdh.dll", EntryPoint = "PdhCollectQueryData")]
        public static extern int Collect(IntPtr query);

        [DllImport("pdh.dll", EntryPoint = "PdhGetFormattedCounterValue")]
        public static extern int GetValue(IntPtr counter, uint format, IntPtr type, out Value value);

        [DllImport("pdh.dll", CharSet = CharSet.Unicode, EntryPoint = "PdhGetFormattedCounterArrayW")]
        public static extern int GetArray(IntPtr counter, uint format, ref int bytes, out int count, IntPtr items);

        [DllImport("pdh.dll", EntryPoint = "PdhCloseQuery")]
        public static extern int CloseQuery(IntPtr query);
    }
}
