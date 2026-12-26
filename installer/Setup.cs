using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("Vitals Setup")]
[assembly: AssemblyProduct("Vitals")]
[assembly: AssemblyVersion("2.0.0.0")]

namespace VitalsSetup
{
    // Per-user install, so no administrator rights. The same exe, copied as Uninstall.exe, removes it.
    internal static class Setup
    {
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\VitalsHwbar";
        // Version 1 used this name, which another app called Vitals uses too.
        private const string OldUninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\Vitals";

        private static readonly string Folder = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Programs\Vitals");
        private static readonly string App = Path.Combine(Folder, "Vitals.exe");
        private static readonly string Remover = Path.Combine(Folder, "Uninstall.exe");
        private static readonly string SettingsFile = Path.Combine(Folder, "settings.txt");

        [STAThread]
        private static int Main(string[] args)
        {
            bool silent = Array.IndexOf(args, "/silent") >= 0;
            bool remove = Array.IndexOf(args, "/uninstall") >= 0;
            bool start = Array.IndexOf(args, "/start") >= 0; // an update from inside the app wants it back
            if (!silent)
            {
                SetProcessDPIAware(); // sharp text on scaled screens
                Application.EnableVisualStyles();
                Application.Run(remove ? RemoveWindow() : InstallWindow());
                return 0;
            }
            try
            {
                if (remove) Uninstall();
                else
                {
                    Install(Choice.WantsStartup(ReadSettings()), false);
                    if (start) Process.Start(App);
                }
                return 0;
            }
            catch (IOException) { return 1; }
            catch (UnauthorizedAccessException) { return 1; }
        }

        private static Window InstallWindow()
        {
            return new Window("Install", new[] { "Start with Windows", "Desktop shortcut" }, new[] { Choice.WantsStartup(ReadSettings()), false },
                delegate(bool[] on)
                {
                    Install(on[0], on[1]);
                    Process.Start(App);
                    return "Installed. Vitals is in the bottom right corner.";
                });
        }

        private static Window RemoveWindow()
        {
            return new Window("Remove", new string[0], new bool[0], delegate(bool[] on)
            {
                Uninstall();
                return "Vitals has been removed.";
            });
        }

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool SetProcessDPIAware();

        private static void Install(bool startWithWindows, bool desktopShortcut)
        {
            StopApp();
            Directory.CreateDirectory(Folder);
            using (Stream source = Assembly.GetExecutingAssembly().GetManifestResourceStream("Vitals.exe"))
            using (FileStream target = File.Create(App))
                source.CopyTo(target);
            File.Copy(Application.ExecutablePath, Remover, true);

            Shortcut(Environment.SpecialFolder.Programs);
            if (desktopShortcut) Shortcut(Environment.SpecialFolder.DesktopDirectory);
            using (RegistryKey run = Registry.CurrentUser.CreateSubKey(RunKey))
            {
                if (startWithWindows) run.SetValue("Vitals", "\"" + App + "\"");
                else run.DeleteValue("Vitals", false);
            }
            File.WriteAllText(SettingsFile, Choice.Record(ReadSettings(), startWithWindows));
            ForgetOldEntry();
            using (RegistryKey entry = Registry.CurrentUser.CreateSubKey(UninstallKey))
            {
                entry.SetValue("DisplayName", "Vitals HWBar");
                entry.SetValue("Publisher", "KumarRoushan9234");
                entry.SetValue("DisplayVersion", "2.0.0");
                entry.SetValue("DisplayIcon", App);
                entry.SetValue("InstallLocation", Folder);
                entry.SetValue("UninstallString", "\"" + Remover + "\" /uninstall");
                entry.SetValue("QuietUninstallString", "\"" + Remover + "\" /uninstall /silent");
                entry.SetValue("NoModify", 1, RegistryValueKind.DWord);
                entry.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            }
        }

        private static void Uninstall()
        {
            StopApp();
            using (RegistryKey run = Registry.CurrentUser.OpenSubKey(RunKey, true))
                if (run != null) run.DeleteValue("Vitals", false);
            Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);
            ForgetOldEntry();
            File.Delete(ShortcutPath(Environment.SpecialFolder.Programs));
            File.Delete(ShortcutPath(Environment.SpecialFolder.DesktopDirectory));
            File.Delete(App);
            File.Delete(SettingsFile);

            // A running exe cannot delete itself, so a hidden shell finishes after we exit.
            Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "cmd.exe"),
                "/c for /l %i in (1,1,600) do @if exist \"" + Remover + "\" (ping 127.0.0.1 -n 2 >nul & del \"" + Remover
                    + "\" 2>nul) else (rmdir \"" + Folder + "\" 2>nul & exit)")
                { CreateNoWindow = true, UseShellExecute = false, WorkingDirectory = Environment.SystemDirectory });
        }

        // Only ours: the other app's entry points at another folder.
        private static void ForgetOldEntry()
        {
            bool ours;
            using (RegistryKey old = Registry.CurrentUser.OpenSubKey(OldUninstallKey))
                ours = old != null && string.Equals(old.GetValue("InstallLocation") as string, Folder, StringComparison.OrdinalIgnoreCase);
            if (ours) Registry.CurrentUser.DeleteSubKeyTree(OldUninstallKey, false);
        }

        private static string ReadSettings()
        {
            return File.Exists(SettingsFile) ? File.ReadAllText(SettingsFile) : "";
        }

        // Stops only the installed copy.
        private static void StopApp()
        {
            foreach (Process process in Process.GetProcessesByName("Vitals"))
            {
                using (process)
                {
                    try
                    {
                        if (!string.Equals(process.MainModule.FileName, App, StringComparison.OrdinalIgnoreCase)) continue;
                        process.Kill();
                        process.WaitForExit(5000);
                    }
                    catch (System.ComponentModel.Win32Exception) { }
                    catch (InvalidOperationException) { } // it exited on its own
                }
            }
        }

        private static string ShortcutPath(Environment.SpecialFolder where)
        {
            return Path.Combine(Environment.GetFolderPath(where), "Vitals.lnk");
        }

        private static void Shortcut(Environment.SpecialFolder where)
        {
            Type type = Type.GetTypeFromProgID("WScript.Shell");
            object shell = Activator.CreateInstance(type);
            object link = type.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell,
                new object[] { ShortcutPath(where) });
            link.GetType().InvokeMember("TargetPath", BindingFlags.SetProperty, null, link, new object[] { App });
            link.GetType().InvokeMember("Save", BindingFlags.InvokeMethod, null, link, null);
        }
    }
}
