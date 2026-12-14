using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;

namespace Vitals
{
    // Samples every process. Lives only while the panel is open.
    public sealed class Processes : IDisposable
    {
        private const int SystemProcessInformation = 5;
        private const int LengthMismatch = unchecked((int)0xC0000004);
        private const int MoreData = unchecked((int)0x800007D2);

        private static readonly Dictionary<string, string> descriptions =
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            { { "dwm", "Desktop Window Manager" }, { "csrss", "Client Server Runtime" }, { "System", "System" } };

        private readonly Stopwatch clock = new Stopwatch();
        private Dictionary<long, long> lastCpu = new Dictionary<long, long>();
        private IntPtr query;
        private IntPtr counter;

        public Processes()
        {
            if (Pdh.OpenQuery(null, IntPtr.Zero, out query) != 0
                || Pdh.AddEnglishCounter(query, @"\GPU Engine(*)\Utilization Percentage", IntPtr.Zero, out counter) != 0)
                counter = IntPtr.Zero;
        }

        public void Dispose()
        {
            if (query != IntPtr.Zero) Pdh.CloseQuery(query);
            query = counter = IntPtr.Zero;
        }

        // CPU and GPU are rates, so they read zero on the first call.
        public List<Usage> Sample()
        {
            Dictionary<int, double> gpu = SampleGpu();
            double elapsed = clock.Elapsed.Ticks * (double)Environment.ProcessorCount;
            clock.Restart();

            var usages = new List<Usage>();
            var cpu = new Dictionary<long, long>();
            int size = 1 << 19, needed, status;
            IntPtr buffer = Marshal.AllocHGlobal(size);
            try
            {
                while ((status = NtQuerySystemInformation(SystemProcessInformation, buffer, size, out needed)) == LengthMismatch)
                {
                    size = needed + (1 << 16);
                    buffer = Marshal.ReAllocHGlobal(buffer, new IntPtr(size));
                }
                if (status != 0) return usages;

                // Offsets of SYSTEM_PROCESS_INFORMATION on 64-bit Windows.
                for (IntPtr entry = buffer; ; )
                {
                    int pid = (int)Marshal.ReadInt64(entry, 80);
                    IntPtr name = Marshal.ReadIntPtr(entry, 64);
                    if (pid != 0 && name != IntPtr.Zero)
                    {
                        long key = Marshal.ReadInt64(entry, 32) ^ ((long)pid << 40); // creation time guards pid reuse
                        long busy = Marshal.ReadInt64(entry, 40) + Marshal.ReadInt64(entry, 48);
                        cpu[key] = busy;
                        long before;
                        double graphics;
                        gpu.TryGetValue(pid, out graphics);
                        string file = Marshal.PtrToStringUni(name, Marshal.ReadInt16(entry, 56) / 2);
                        usages.Add(new Usage
                        {
                            Name = Path.GetFileNameWithoutExtension(file),
                            Pid = pid,
                            Cpu = lastCpu.TryGetValue(key, out before) && elapsed > 0
                                ? Math.Min(100, 100 * (busy - before) / elapsed) : 0,
                            Gpu = graphics,
                            Memory = Marshal.ReadInt64(entry, 8)
                        });
                    }
                    int next = Marshal.ReadInt32(entry, 0);
                    if (next == 0) break;
                    entry = IntPtr.Add(entry, next);
                }
            }
            finally { Marshal.FreeHGlobal(buffer); }
            lastCpu = cpu;
            return usages;
        }

        // The product name from the program file; protected processes keep their process name.
        public static string Describe(Usage usage)
        {
            string description;
            if (descriptions.TryGetValue(usage.Name, out description)) return description;
            description = usage.Name;
            try
            {
                using (Process process = Process.GetProcessById(usage.Pid))
                {
                    string text = FileVersionInfo.GetVersionInfo(process.MainModule.FileName).FileDescription;
                    if (!string.IsNullOrWhiteSpace(text)) description = text.Trim();
                }
            }
            catch (Win32Exception) { }               // access denied
            catch (ArgumentException) { }            // already exited
            catch (InvalidOperationException) { }    // exited while reading
            catch (FileNotFoundException) { }
            descriptions[usage.Name] = description;
            return description;
        }

        // Per process: add up each engine type, then take the busiest one.
        private Dictionary<int, double> SampleGpu()
        {
            var result = new Dictionary<int, double>();
            if (counter == IntPtr.Zero || Pdh.Collect(query) != 0) return result;
            int bytes = 0, count;
            if (Pdh.GetArray(counter, Pdh.FormatDouble, ref bytes, out count, IntPtr.Zero) != MoreData) return result;
            IntPtr buffer = Marshal.AllocHGlobal(bytes);
            try
            {
                if (Pdh.GetArray(counter, Pdh.FormatDouble, ref bytes, out count, buffer) != 0) return result;
                var engines = new Dictionary<string, double>();
                for (int i = 0; i < count; i++)
                {
                    IntPtr item = IntPtr.Add(buffer, i * 24); // name pointer, status, value
                    string name = Marshal.PtrToStringUni(Marshal.ReadIntPtr(item));
                    int type = name.IndexOf("engtype_", StringComparison.Ordinal);
                    string[] parts = name.Split('_');
                    int pid;
                    if (type < 0 || parts.Length < 2 || !int.TryParse(parts[1], out pid)) continue;
                    string key = pid + "|" + name.Substring(type);
                    double sum, best;
                    engines.TryGetValue(key, out sum);
                    sum += BitConverter.Int64BitsToDouble(Marshal.ReadInt64(item, 16));
                    engines[key] = sum;
                    result.TryGetValue(pid, out best);
                    result[pid] = Math.Min(100, Math.Max(best, sum));
                }
            }
            finally { Marshal.FreeHGlobal(buffer); }
            return result;
        }

        [DllImport("ntdll.dll")]
        private static extern int NtQuerySystemInformation(int type, IntPtr buffer, int length, out int needed);
    }
}
