using System;
using System.Collections.Generic;

namespace Vitals
{
    public enum SortBy { Cpu, Memory, Gpu }

    public sealed class Usage
    {
        public string Name;
        public int Pid;        // one process of the group, used to look up its description
        public int Count = 1;
        public double Cpu;     // percent of all cores
        public long Memory;    // private working set, as Task Manager shows it
        public double Gpu;     // percent of the busiest engine

        public double Value(SortBy by)
        {
            if (by == SortBy.Cpu) return Cpu;
            return by == SortBy.Gpu ? Gpu : Memory;
        }
    }

    public static class Ranking
    {
        // Groups the processes of one app together (like Task Manager) and returns the biggest.
        public static List<Usage> Top(IEnumerable<Usage> processes, SortBy by, int count)
        {
            var groups = new Dictionary<string, Usage>(StringComparer.OrdinalIgnoreCase);
            foreach (Usage process in processes)
            {
                Usage group;
                if (!groups.TryGetValue(process.Name, out group))
                {
                    groups[process.Name] = new Usage { Name = process.Name, Pid = process.Pid, Cpu = process.Cpu,
                                                       Memory = process.Memory, Gpu = process.Gpu };
                    continue;
                }
                group.Count++;
                group.Cpu += process.Cpu;
                group.Memory += process.Memory;
                group.Gpu = Math.Min(100, group.Gpu + process.Gpu);
            }
            var sorted = new List<Usage>(groups.Values);
            sorted.Sort(delegate(Usage a, Usage b)
            {
                int order = b.Value(by).CompareTo(a.Value(by));
                return order != 0 ? order : b.Memory.CompareTo(a.Memory);
            });
            if (sorted.Count > count) sorted.RemoveRange(count, sorted.Count - count);
            return sorted;
        }
    }
}
