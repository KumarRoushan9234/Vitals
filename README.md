<div align="center">

<img src="assets/vitals.png" width="96" alt="">

# Vitals

**Your PC's heartbeat, in the corner of your screen.**

CPU, GPU and RAM, in a box so small it's almost shy. On Windows and Linux.

Made for the love of the game.

**[Website](https://kumarroushan9234.github.io/Vitals/)** · **[Releases](https://github.com/KumarRoushan9234/Vitals/releases)**

<img src="docs/img/hero.png" width="460" alt="The Vitals widget running hot, with its popup of top apps open above it">

</div>

## Get it

**Windows** (64-bit), in PowerShell:

```powershell
irm https://kumarroushan9234.github.io/Vitals/install.ps1 | iex
```

**Linux** (x86_64 and ARM64), in a terminal:

```sh
curl -fsSL https://kumarroushan9234.github.io/Vitals/install.sh | sh
```

Neither needs an admin password, and both check what they downloaded before running it. Or take a file yourself:

| Download | For | Memory it uses |
|---|---|---|
| [**VitalsRustSetup.exe**](https://github.com/KumarRoushan9234/Vitals/releases/latest/download/VitalsRustSetup.exe) | Windows, Rust | about 5 MB |
| [**VitalsSetup.exe**](https://github.com/KumarRoushan9234/Vitals/releases/latest/download/VitalsSetup.exe) | Windows, C# | about 10 MB |
| [**.deb and .tar.gz**](https://github.com/KumarRoushan9234/Vitals/releases/latest) | Linux | about 6 MB |

On Windows the Rust one has everything on this page. The C# one is the original little widget: CPU, GPU and RAM, with fixes but no new features. Installing one replaces the other.

To update, open the popup and click **Check for updates** (Rust version). If there is a newer release, one more click downloads it from GitHub, checks it against the release's fingerprint and restarts Vitals with your settings. A Linux copy installed from a package opens the download page instead.

The installers are not signed, so Windows may warn you the first time. Changed your mind later? Remove it from Windows Settings, Apps, or on Linux run the line above with `| sh -s -- --uninstall` at the end. No hard feelings.

## Just a little project

I wanted to try Rust and was looking for a project to try it on, so I built the same little widget twice: once in C# and once in Rust. This is the result.

It is a basic project, made for the love of the game. No company, no grand plan. Just a tiny box that answers "why is my laptop so warm?" without opening Task Manager.

No ads, no account, and it never phones home. It goes online only when you click **Check for updates**, and then only to GitHub. It doesn't even own a phone.

## A day in the life

The hotter things get, the redder the box gets. A little bar fills up under each part as it works, and when something is properly cooking, it throbs at you. (Turn off animations in your system settings if you prefer it still.)

| An ordinary moment | Getting busy | Flat out |
|---|---|---|
| <img src="docs/img/calm.png" width="280" alt="Light load"> | <img src="docs/img/busy.png" width="280" alt="Medium load"> | <img src="docs/img/hot.png" width="280" alt="Full load"> |

RAM is red in all three because that laptop really was nearly full. Vitals does not sugarcoat.

## Choose what it shows

**Settings**, **Show**. Three to start with, seven if you are curious.

| | Shows |
|---|---|
| CPU | How busy, and how fast |
| GPU | How busy, and how warm |
| RAM | How full |
| SYS | A temperature from the computer itself, and processor watts where the system allows |
| NET | Download and upload |
| DSK | How busy the disk is, and how much it moves |
| BAT | Battery left |

A reading your computer cannot give shows `—`, never a made-up number.

<img src="docs/img/panels.png" width="820" alt="The popup with all graphs, and with Settings open">

## Make it yours

Wide, tall, tiny, or see-through like a polite ghost.

<img src="docs/img/shapes.png" width="820" alt="Horizontal, half transparent, vertical and mini widgets">

| You want to | Do this |
|---|---|
| Move it | Drag it anywhere |
| Make it tiny | Hover and press –. Click the tiny one to grow it back |
| Get the popup from the tiny one | Right-click it |
| Stand it up tall | **Settings**, **Vertical** |
| Make it a ghost | **Settings**, **Opacity** |
| Glue it to one spot | **Settings**, **Lock position** (it still hops up out of the taskbar's way) |
| Click right through it | **Settings**, **Click-through**. Everything passes through except the small **⋯**, which opens the popup |
| Have it there every morning | Nothing to do: it starts when you log in. Turn that off in **Settings** |
| Hide it with the keyboard | Windows: turn on **Settings**, **Hide and show with Alt+`** (the key above Tab). Linux: give `vitals-hwbar --toggle` a shortcut in your desktop's settings |
| Be told when it runs hot | **Settings**, **Warn when graphics stays hot** |
| Pick the other graphics card | **Settings**, **Graphics card** (shown when there are two) |
| Tuck it away | Hover and press ✕. Vitals keeps running: open Vitals again to bring it back (or click its tray icon on Windows) |
| Say goodbye | Open the popup, then **Quit Vitals** |

It stays on top, keeps clear of your taskbar or panel, and on Windows drops into the corner when the taskbar hides without ever waking it.

## Who's eating your PC?

Click the box. You get the last minute as graphs, with the highest values, and the ten hungriest apps, fewer on a short screen (click **CPU**, **Memory** or **GPU** to sort). Point at an app and **End** appears; it asks first. There is also your hardware under **This PC**, and a shortcut to the task manager.

## Day or night

It follows your light or dark setting.

<img src="docs/img/light.png" width="460" alt="Vitals in the light theme">

<sub>Screenshots are drawn by the real app. The popups show sample readings and made-up app names, and the backdrops were added for looks.</sub>

## On Linux

<img src="docs/img/linux.png" width="392" alt="Vitals on GNOME, with its popup open">

The same widget, written in Rust. No tray icon: after ✕, open Vitals again. On GNOME it runs through XWayland, because GNOME offers no other way to stay on top. KDE, Sway, Hyprland and COSMIC use their own always-on-top layer.

Tested on GNOME, KDE and Sway in a virtual setup, not yet on a real Linux computer. If something is off on yours, an issue is very welcome.

## Build it yourself

On Windows there is nothing to download for the C# one: Windows already ships the compiler. If Rust is installed, the same script builds that version too. Quit Vitals first.

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

On Linux, with Rust installed:

```sh
cargo build --release --locked --manifest-path rust/Cargo.toml
```

The C# app lives in `src`, the Rust one in `rust` (`windows` and `linux` folders for what differs), the installer in `installer`.

## How it works

On Windows, only what it already has in its pockets, with no extra libraries. On Linux it reads `/proc` and `/sys`, and uses a few small Rust libraries to draw. Every 2 seconds it asks a few polite questions. Here are some, in C#.

**"How busy is the processor?"** Windows counts the time it spent napping. Everything else was work.

```csharp
return Clamp((int)Math.Round(100.0 * (totalDelta - idleDelta) / totalDelta));
```

**"How fast is it running?"** The normal speed, times how hard it's pushing right now.

```csharp
return baseMhz * value.Number / 100 / 1000;
```

**"Hey graphics card, you warm?"** Windows already knows, the same way Task Manager does. No vendor software invited.

```csharp
if (deciDegrees > 0) temperature = (deciDegrees + 5) / 10;
```

And if nothing changed, it doesn't redraw. Lazy? No. Efficient.

## The honest bit

- Made and tested on one Windows 11 laptop (64-bit). Your mileage may vary.
- No CPU die temperature on Windows. It is locked behind a driver and admin rights. **SYS** shows the computer's own sensor instead, which on some laptops reads high.
- No fan speed or fan control.
- Linux: not yet tried on real hardware, so sensors there are the least proven part.
- Untested: whether asking the graphics card keeps it awake on battery.
- Windows: the Start menu and some full-screen games can draw over it. Even Vitals knows its place.

## License

[MIT](LICENSE). Take it, change it, ship it.
