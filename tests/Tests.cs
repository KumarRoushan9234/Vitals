using System;
using System.Drawing;
using System.Threading;

namespace Vitals
{
    internal static class Tests
    {
        private static int failures;
        private static readonly Rectangle Screen = new Rectangle(0, 0, 1920, 1080);
        private static readonly Rectangle Shown = new Rectangle(0, 1032, 1920, 48);
        private static readonly Rectangle Hidden = new Rectangle(0, 1078, 1920, 48);
        private static readonly Size Widget = new Size(210, 36);

        private static int Main()
        {
            var auto = new Settings();
            Check("sits above a shown taskbar with a gap", At(auto, Shown, false) == new Point(1700, 986));
            Check("hidden taskbar: bottom right, clear of the edge", At(auto, Hidden, false) == new Point(1700, 1034));
            Check("fullscreen: bottom right", At(auto, Shown, true) == new Point(1700, 1034));
            Check("missing taskbar: bottom right", At(auto, Rectangle.Empty, false) == new Point(1700, 1034));
            Check("off-screen saved position is pulled back",
                  At(new Settings { Free = new Point(9000, -500) }, Shown, false) == new Point(1710, 0));
            var low = new Settings { Free = new Point(300, 1070) };
            Check("dragged low: stays above the taskbar", At(low, Shown, false) == new Point(300, 986));
            Check("dragged low: stays off the reveal edge", At(low, Hidden, false) == new Point(300, 1034));
            Check("dragged elsewhere: stays there",
                  At(new Settings { Free = new Point(500, 200) }, Shown, false) == new Point(500, 200));

            var locked = new Settings { Free = new Point(1, 1), Pinned = new Point(1700, 1044) };
            Check("locked: steps above a shown taskbar", At(locked, Shown, false) == new Point(1700, 986));
            Check("locked: stays where it was put",
                  At(new Settings { Pinned = new Point(500, 200) }, Shown, false) == new Point(500, 200));
            Check("locked off screen: pulled back",
                  At(new Settings { Pinned = new Point(9000, 9000) }, Shown, false) == new Point(1710, 986));

            var auto2 = new Settings();
            var topBar = new Rectangle(0, 0, 1920, 48);
            var right = new Rectangle(1872, 0, 48, 1080);
            Check("taskbar on top: the corner is left alone", At(auto2, topBar, false) == new Point(1700, 1034));
            Check("taskbar on top: the widget goes below it",
                  At(new Settings { Free = new Point(300, 0) }, topBar, false) == new Point(300, 58));
            Check("taskbar on the right: sits left of it", At(auto2, right, false) == new Point(1652, 1034)
                  && At(new Settings { Free = new Point(1900, 500) }, right, false) == new Point(1652, 500));
            Check("taskbar on the left: sits right of it",
                  At(new Settings { Free = new Point(0, 500) }, new Rectangle(0, 0, 48, 1080), false) == new Point(58, 500));
            Check("hidden side taskbar is ignored", At(auto2, new Rectangle(1918, 0, 48, 1080), false) == new Point(1700, 1034));

            Check("short screens show fewer apps", Placement.AppRows(1040, 370, 22, 10) == 10
                  && Placement.AppRows(520, 370, 22, 10) == 6 && Placement.AppRows(300, 370, 22, 10) == 0);

            var area = new Rectangle(0, 0, 1920, 1000);
            Check("popup above grows upwards", Placement.UnfoldTop(true, new Rectangle(0, 500, 340, 400), 500, area) == 400
                  && Placement.UnfoldTop(true, new Rectangle(0, 100, 340, 400), 900, area) == 0);
            Check("popup below never grows off screen",
                  Placement.UnfoldTop(false, new Rectangle(0, 200, 340, 400), 600, area) == 200
                  && Placement.UnfoldTop(false, new Rectangle(0, 600, 340, 400), 900, area) == 100);

            Settings copy = Settings.Parse(new Settings { Free = new Point(-3, 4), Pinned = new Point(5, 6),
                ClickThrough = true, Vertical = true, Opacity = 70 }.Serialize());
            Check("settings round trip", copy.Free == new Point(-3, 4) && copy.Pinned == new Point(5, 6)
                  && copy.ClickThrough && copy.Vertical && copy.Opacity == 70);
            Check("opacity can never hide the widget", Settings.Parse("opacity=0").Opacity == 30
                  && Settings.Parse("opacity=500").Opacity == 100 && Settings.Parse("opacity=x").Opacity == 100);
            Settings junk = Settings.Parse("free=1\nclickThrough=yes\n=\nfree=99999999999,1\nhello");
            Check("junk settings are ignored", junk.Free == null && junk.Pinned == null && !junk.ClickThrough && junk.Opacity == 100);

            Check("starts with Windows unless turned off", new Settings().Startup && !Settings.Parse("startup=0").Startup
                  && Settings.Parse(new Settings { Startup = false }.Serialize()).Startup == false);
            Check("installer: on by default, off stays off", VitalsSetup.Choice.WantsStartup("")
                  && !VitalsSetup.Choice.WantsStartup("mini=1\r\nstartup=0\r\n")
                  && VitalsSetup.Choice.Record("mini=1\nstartup=1\n", false) == "mini=1\nstartup=0\n"
                  && VitalsSetup.Choice.Record("", true) == "startup=1\n");

            var screen = Screen;
            Check("mini at bottom right keeps that corner",
                  Placement.Resize(new Rectangle(1700, 986, 210, 36), new Size(78, 20), screen) == new Point(1832, 1002));
            Check("mini at top left keeps that corner",
                  Placement.Resize(new Rectangle(10, 10, 210, 36), new Size(78, 20), screen) == new Point(10, 10));
            Check("mini is remembered", Settings.Parse(new Settings { Mini = true }.Serialize()).Mini);
            Check("calm is not hot", Look.Heat(10, 50, 40) == 0 && Look.Heat(null, 50, null) == 0);
            Check("load or temperature can make it hot",
                  Look.Heat(95, 50, 40) == 1 && Look.Heat(5, 50, 90) == 1 && Look.Heat(5, 50, 75) == 0.5);
            Check("colors mix and stay in range", Look.Mix(Color.Black, Color.White, 0.5).R == 128
                  && Look.Mix(Color.Black, Color.White, 7).R == 255 && Look.Mix(Color.Black, Color.White, -1).R == 0);
            Check("glide starts and ends exactly", Look.Glide(2, 8, 0) == 2 && Look.Glide(2, 8, 1) == 8
                  && Look.Glide(2, 8, 0.5) > 5 && Look.Glide(2, 8, 9) == 8);

            var list = new[]
            {
                new Usage { Name = "brave", Memory = 100, Cpu = 1 }, new Usage { Name = "Brave", Memory = 300, Cpu = 2 },
                new Usage { Name = "node", Memory = 200, Cpu = 9 }, new Usage { Name = "idle", Memory = 1 }
            };
            var top = Ranking.Top(list, SortBy.Memory, 2);
            Check("apps are grouped and ranked by memory",
                  top.Count == 2 && top[0].Name == "brave" && top[0].Memory == 400 && top[0].Count == 2);
            Check("ranking by cpu", Ranking.Top(list, SortBy.Cpu, 1)[0].Name == "node");
            Check("grouping does not change the input", list[0].Memory == 100);

            using (var processes = new Processes())
            {
                processes.Sample();
                Thread.Sleep(500);
                var watch = System.Diagnostics.Stopwatch.StartNew();
                var live = Ranking.Top(processes.Sample(), SortBy.Memory, 10);
                long took = watch.ElapsedMilliseconds;
                Check("ten live apps with sane values", live.Count == 10 && live[0].Memory > 0 && live.TrueForAll(
                      delegate(Usage u) { return u.Cpu >= 0 && u.Cpu <= 100.5 && u.Gpu >= 0 && u.Gpu <= 100; }));
                foreach (Usage u in live)
                    Console.WriteLine("  {0} x{1}: {2}MB cpu={3:0.0}% gpu={4:0}%",
                        Processes.Describe(u), u.Count, u.Memory >> 20, u.Cpu, u.Gpu);
                Console.WriteLine("  sample took {0}ms", took);

                int self = System.Diagnostics.Process.GetCurrentProcess().Id;
                processes.Sample();
                for (var spin = System.Diagnostics.Stopwatch.StartNew(); spin.ElapsedMilliseconds < 500; ) { }
                Usage me = processes.Sample().Find(delegate(Usage u) { return u.Pid == self; });
                double oneCore = 100.0 / Environment.ProcessorCount;
                Check("a busy core shows up as its share of cpu", me != null && me.Cpu > oneCore * 0.6 && me.Cpu < oneCore * 2);
                double gpuSum = 0;
                foreach (Usage u in processes.Sample()) gpuSum += u.Gpu;
                Console.WriteLine("  own cpu={0:0.00}% (one core={1:0.00}%), gpu across processes={2:0.00}%", me.Cpu, oneCore, gpuSum);
            }

            var info = SystemInfo.Read();
            foreach (var row in info) Console.WriteLine("  {0}: {1}", row.Key, row.Value);
            Check("system info is filled in", info.Count >= 5 && SystemInfo.Uptime().Length > 1);

            var sensors = new Sensors();
            Thread.Sleep(500);
            Reading now = sensors.Read();
            Check("cpu usage in range", now.CpuPercent >= 0 && now.CpuPercent <= 100);
            Check("cpu speed is plausible", now.CpuGhz > 0.3 && now.CpuGhz < 7);
            Check("ram in range", now.RamUsedGb > 0 && now.RamUsedGb <= now.RamTotalGb);
            Console.WriteLine("live: cpu={0}% ram={1}% {2:0.0}/{3:0.0}GB gpu={4}% {5}C vram={6}MB cpu={7:0.00}GHz",
                now.CpuPercent, now.RamPercent, now.RamUsedGb, now.RamTotalGb, now.GpuPercent, now.GpuTemp,
                now.GpuMemoryUsedMb, now.CpuGhz);

            Console.WriteLine(failures == 0 ? "all tests passed" : failures + " failed");
            return failures;
        }

        private static Point At(Settings settings, Rectangle taskbar, bool fullscreen)
        {
            return Placement.Choose(settings, Screen, Screen, taskbar, fullscreen, Widget, 10);
        }

        private static void Check(string name, bool passed)
        {
            if (!passed) failures++;
            Console.WriteLine((passed ? "ok   " : "FAIL ") + name);
        }
    }
}
