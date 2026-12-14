using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using Microsoft.Win32;

namespace Vitals
{
    // What this PC is. Read from the registry and user32, which is far cheaper than WMI.
    public static class SystemInfo
    {
        private const int AttachedToDesktop = 1;

        public static List<KeyValuePair<string, string>> Read()
        {
            var rows = new List<KeyValuePair<string, string>>();
            Add(rows, "Device", Machine(@"HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName"));
            string cpu = Machine(@"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString");
            Add(rows, "Processor", cpu);
            Add(rows, "Threads", Environment.ProcessorCount.ToString(CultureInfo.InvariantCulture));
            foreach (string adapter in Adapters()) Add(rows, "Graphics", adapter.Replace("(TM)", ""));
            var memory = new MemoryStatus();
            memory.Length = (uint)Marshal.SizeOf(typeof(MemoryStatus));
            if (GlobalMemoryStatusEx(ref memory))
                Add(rows, "Memory", (memory.TotalPhys / (1024.0 * 1024 * 1024)).ToString("0.0", CultureInfo.InvariantCulture) + " GB");
            Add(rows, "Windows", WindowsName());
            return rows;
        }

        public static string Uptime()
        {
            TimeSpan up = TimeSpan.FromMilliseconds(GetTickCount64());
            if (up.Days > 0) return up.Days + "d " + up.Hours + "h";
            return up.Hours > 0 ? up.Hours + "h " + up.Minutes + "m" : up.Minutes + "m";
        }

        private static void Add(List<KeyValuePair<string, string>> rows, string label, string value)
        {
            if (!string.IsNullOrWhiteSpace(value)) rows.Add(new KeyValuePair<string, string>(label, value.Trim()));
        }

        // The registry still says "Windows 10" on Windows 11, so go by the build number.
        private static string WindowsName()
        {
            const string key = @"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
            int build;
            if (!int.TryParse(Machine(key, "CurrentBuild"), out build)) return null;
            return (build >= 22000 ? "Windows 11 " : "Windows 10 ") + Machine(key, "DisplayVersion") + " (" + build + ")";
        }

        private static string[] Adapters()
        {
            var names = new List<string>();
            var device = new DisplayDevice();
            device.Size = Marshal.SizeOf(typeof(DisplayDevice));
            for (uint i = 0; EnumDisplayDevices(null, i, ref device, 0); i++)
            {
                string name = device.Description;
                bool real = (device.Flags & AttachedToDesktop) != 0 || name.Contains("NVIDIA") || name.Contains("AMD");
                if (real && !names.Contains(name)) names.Add(name);
            }
            return names.ToArray();
        }

        private static string Machine(string path, string name)
        {
            using (RegistryKey key = Registry.LocalMachine.OpenSubKey(path))
                return key == null ? null : key.GetValue(name) as string;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct DisplayDevice
        {
            public int Size;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Description;
            public int Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Id;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MemoryStatus
        {
            public uint Length, MemoryLoad;
            public ulong TotalPhys, AvailPhys, TotalPageFile, AvailPageFile, TotalVirtual, AvailVirtual, AvailExtendedVirtual;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool EnumDisplayDevices(string device, uint index, ref DisplayDevice info, uint flags);

        [DllImport("kernel32.dll")]
        private static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);

        [DllImport("kernel32.dll")]
        private static extern ulong GetTickCount64();
    }
}
