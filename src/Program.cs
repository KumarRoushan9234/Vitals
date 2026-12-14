using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace Vitals
{
    internal static class Program
    {
        [STAThread]
        private static void Main()
        {
            bool first;
            using (var mutex = new Mutex(true, "Vitals.SingleInstance", out first))
            {
                if (!first)
                {
                    // Already running, perhaps hidden: ask it to show itself.
                    using (var show = new EventWaitHandle(false, EventResetMode.AutoReset, "Vitals.Show")) show.Set();
                    return;
                }
                SetProcessDPIAware();
                Application.EnableVisualStyles();
                Application.Run(new Widget());
                GC.KeepAlive(mutex);
            }
        }

        [DllImport("user32.dll")]
        private static extern bool SetProcessDPIAware();
    }
}
