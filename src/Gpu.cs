using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Vitals
{
    // The main graphics card, read the way Task Manager does: straight from Windows, with no vendor library.
    // Offsets follow d3dkmthk.h on 64-bit Windows.
    public sealed class Gpu
    {
        private const int StatisticsSize = 808, ResultAt = 24, IdAt = 800;
        private const int AdapterStatistics = 0, SegmentStatistics = 3, NodeStatistics = 5;
        private const int SegmentSizeInfo = 3, AdapterTypeInfo = 15, PerfDataInfo = 62;
        private const int PerfDataSize = 64, TemperatureAt = 56;
        private const uint CanRender = 1, IsSoftware = 4;
        private const int SweepEvery = 8; // reads between looks at engines that have never run

        private readonly uint handle;
        private readonly long luid;
        private readonly int segments;
        private readonly long[] lastBusy;
        private readonly Stopwatch clock = new Stopwatch();
        private int reads;
        public readonly long MemoryTotal; // dedicated video memory in bytes

        private Gpu(uint handle, long luid, long memoryTotal, int segments, int nodes)
        {
            this.handle = handle;
            this.luid = luid;
            this.segments = segments;
            MemoryTotal = memoryTotal;
            lastBusy = new long[nodes];
        }

        // The adapter with the most memory of its own, which is the discrete card when there is one.
        public static Gpu Open()
        {
            var adapters = new AdapterInfo[16];
            var list = new AdapterList { Count = (uint)adapters.Length };
            GCHandle pin = GCHandle.Alloc(adapters, GCHandleType.Pinned);
            try
            {
                list.Adapters = pin.AddrOfPinnedObject();
                if (D3DKMTEnumAdapters2(ref list) != 0) return null;
            }
            finally { pin.Free(); }

            int best = -1;
            long bestMemory = -1;
            var data = new byte[24];
            for (int i = 0; i < list.Count; i++)
            {
                if (!Query(adapters[i].Handle, AdapterTypeInfo, data, 4)) continue;
                uint type = BitConverter.ToUInt32(data, 0);
                if ((type & CanRender) == 0 || (type & IsSoftware) != 0) continue;
                if (!Query(adapters[i].Handle, SegmentSizeInfo, data, 24)) continue;
                long memory = BitConverter.ToInt64(data, 0);
                if (memory <= bestMemory) continue;
                best = i;
                bestMemory = memory;
            }
            for (int i = 0; i < list.Count; i++)
                if (i != best) Close(adapters[i].Handle);
            if (best < 0) return null;

            var statistics = new byte[StatisticsSize];
            if (!Statistics(statistics, AdapterStatistics, adapters[best].Luid, 0)) return null;
            return new Gpu(adapters[best].Handle, adapters[best].Luid, bestMemory,
                           BitConverter.ToInt32(statistics, ResultAt), BitConverter.ToInt32(statistics, ResultAt + 4));
        }

        // False means the handle has gone stale (a driver update or reset), so open again.
        public bool Read(out int? percent, out int? temperature, out long? memoryUsed)
        {
            percent = temperature = null;
            memoryUsed = null;
            var perf = new byte[PerfDataSize];
            if (!Query(handle, PerfDataInfo, perf, perf.Length)) return false;
            int deciDegrees = BitConverter.ToInt32(perf, TemperatureAt);
            if (deciDegrees > 0) temperature = (deciDegrees + 5) / 10;

            // Usage is the busiest engine's share of the time since the last read.
            var statistics = new byte[StatisticsSize];
            double elapsed = clock.IsRunning ? clock.Elapsed.Ticks : 0; // both are 100 ns units
            clock.Restart();
            double busiest = 0;
            // Asking about an engine costs time and most are never used, so look at those only now and then.
            bool sweep = reads++ % SweepEvery == 0;
            for (int node = 0; node < lastBusy.Length; node++)
            {
                if (lastBusy[node] == 0 && !sweep) continue;
                if (!Statistics(statistics, NodeStatistics, luid, node)) continue;
                long busy = BitConverter.ToInt64(statistics, ResultAt);
                if (elapsed > 0) busiest = Math.Max(busiest, (busy - lastBusy[node]) / elapsed);
                lastBusy[node] = busy;
            }
            if (elapsed > 0) percent = Math.Max(0, Math.Min(100, (int)Math.Round(100 * busiest)));

            long resident = 0;
            for (int segment = 0; segment < segments; segment++)
            {
                if (!Statistics(statistics, SegmentStatistics, luid, segment)) continue;
                bool sharedWithSystem = BitConverter.ToInt32(statistics, ResultAt + 40) != 0;
                if (!sharedWithSystem) resident += BitConverter.ToInt64(statistics, ResultAt + 16);
            }
            memoryUsed = resident;
            return true;
        }

        public void Close() { Close(handle); }

        private static void Close(uint adapter) { D3DKMTCloseAdapter(ref adapter); }

        private static bool Query(uint adapter, int type, byte[] data, int size)
        {
            GCHandle pin = GCHandle.Alloc(data, GCHandleType.Pinned);
            try
            {
                var query = new AdapterQuery { Handle = adapter, Type = type, Data = pin.AddrOfPinnedObject(), Size = (uint)size };
                return D3DKMTQueryAdapterInfo(ref query) == 0;
            }
            finally { pin.Free(); }
        }

        private static bool Statistics(byte[] buffer, int type, long adapter, int id)
        {
            Array.Clear(buffer, 0, buffer.Length);
            BitConverter.GetBytes(type).CopyTo(buffer, 0);
            BitConverter.GetBytes(adapter).CopyTo(buffer, 4);
            BitConverter.GetBytes(id).CopyTo(buffer, IdAt);
            return D3DKMTQueryStatistics(buffer) == 0;
        }

        [StructLayout(LayoutKind.Sequential, Pack = 4)]
        private struct AdapterInfo
        {
            public uint Handle;
            public long Luid;
            public uint Sources;
            public int Preferred;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct AdapterList
        {
            public uint Count;
            public IntPtr Adapters;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct AdapterQuery
        {
            public uint Handle;
            public int Type;
            public IntPtr Data;
            public uint Size;
        }

        [DllImport("gdi32.dll")]
        private static extern int D3DKMTEnumAdapters2(ref AdapterList list);

        [DllImport("gdi32.dll")]
        private static extern int D3DKMTQueryAdapterInfo(ref AdapterQuery query);

        [DllImport("gdi32.dll")]
        private static extern int D3DKMTQueryStatistics([In, Out] byte[] statistics);

        [DllImport("gdi32.dll")]
        private static extern int D3DKMTCloseAdapter(ref uint adapter);
    }
}
