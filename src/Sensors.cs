using System;
using System.Runtime.InteropServices;
using Microsoft.Win32;

namespace Vitals
{
    // null means "this machine cannot tell us", never zero.
    public struct Reading
    {
        public int? CpuPercent;
        public double? CpuGhz;
        public int? GpuPercent;
        public int? GpuTemp;
        public int? GpuMemoryUsedMb;
        public int? GpuMemoryTotalMb;
        public int? RamPercent;
        public double? RamUsedGb;
        public double? RamTotalGb;
    }

    public sealed class Sensors
    {
        private const double BytesPerGb = 1024.0 * 1024 * 1024;
        private long lastIdle;
        private long lastTotal;
        private Gpu gpu;
        private IntPtr speedQuery;
        private IntPtr speedCounter;
        private readonly double baseMhz;

        public Sensors()
        {
            ReadCpuPercent();
            using (RegistryKey key = Registry.LocalMachine.OpenSubKey(@"HARDWARE\DESCRIPTION\System\CentralProcessor\0"))
                baseMhz = key == null ? 0 : Convert.ToDouble(key.GetValue("~MHz", 0));
            if (Pdh.OpenQuery(null, IntPtr.Zero, out speedQuery) == 0
                && Pdh.AddEnglishCounter(speedQuery, @"\Processor Information(_Total)\% Processor Performance",
                                         IntPtr.Zero, out speedCounter) == 0)
                Pdh.Collect(speedQuery); // a rate: the next read has something to compare against
            else speedCounter = IntPtr.Zero;
            gpu = Gpu.Open();
            Reading ignored = new Reading();
            ReadGpu(ref ignored); // usage is a rate, so take the first sample now
        }

        public Reading Read()
        {
            var reading = new Reading();
            reading.CpuPercent = ReadCpuPercent();
            reading.CpuGhz = ReadCpuGhz();
            ReadRam(ref reading);
            ReadGpu(ref reading);
            return reading;
        }

        private int? ReadCpuPercent()
        {
            long idle, kernel, user;
            if (!GetSystemTimes(out idle, out kernel, out user)) return null;
            long total = kernel + user; // kernel time already includes idle time
            long totalDelta = total - lastTotal;
            long idleDelta = idle - lastIdle;
            lastTotal = total;
            lastIdle = idle;
            if (totalDelta <= 0) return null;
            return Clamp((int)Math.Round(100.0 * (totalDelta - idleDelta) / totalDelta));
        }

        // The same figure Task Manager shows: the base clock scaled by how fast the cores are running.
        private double? ReadCpuGhz()
        {
            Pdh.Value value;
            if (speedCounter == IntPtr.Zero || baseMhz <= 0 || Pdh.Collect(speedQuery) != 0
                || Pdh.GetValue(speedCounter, Pdh.FormatDouble | Pdh.NoCap100, IntPtr.Zero, out value) != 0)
                return null;
            return baseMhz * value.Number / 100 / 1000;
        }

        private static void ReadRam(ref Reading reading)
        {
            var status = new MemoryStatus();
            status.Length = (uint)Marshal.SizeOf(typeof(MemoryStatus));
            if (!GlobalMemoryStatusEx(ref status)) return;
            reading.RamPercent = (int)status.MemoryLoad;
            reading.RamTotalGb = status.TotalPhys / BytesPerGb;
            reading.RamUsedGb = (status.TotalPhys - status.AvailPhys) / BytesPerGb;
        }

        private void ReadGpu(ref Reading reading)
        {
            if (gpu == null && (gpu = Gpu.Open()) == null) return;
            int? percent, temperature;
            long? used;
            if (!gpu.Read(out percent, out temperature, out used))
            {
                gpu.Close();
                gpu = null;
                return;
            }
            reading.GpuPercent = percent;
            reading.GpuTemp = temperature;
            if (gpu.MemoryTotal == 0) return;
            reading.GpuMemoryUsedMb = (int)(used.Value / (1024 * 1024));
            reading.GpuMemoryTotalMb = (int)(gpu.MemoryTotal / (1024 * 1024));
        }

        private static int Clamp(int percent)
        {
            return Math.Max(0, Math.Min(100, percent));
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MemoryStatus
        {
            public uint Length, MemoryLoad;
            public ulong TotalPhys, AvailPhys, TotalPageFile, AvailPageFile, TotalVirtual, AvailVirtual, AvailExtendedVirtual;
        }

        [DllImport("kernel32.dll")]
        private static extern bool GetSystemTimes(out long idle, out long kernel, out long user);

        [DllImport("kernel32.dll")]
        private static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);
    }
}
