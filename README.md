<div align="center">

<img src="assets/vitals.png" width="96" alt="">

# Vitals

**Your PC's heartbeat, in the corner of your screen.**

CPU, GPU and RAM, in a box so small it's almost shy.

Made for the love of the game.

**[Website](https://kumarroushan9234.github.io/Vitals/)** · **[Releases](https://github.com/KumarRoushan9234/Vitals/releases)**

<img src="docs/img/hero.png" width="460" alt="The Vitals widget running hot, with its popup of top apps open above it">

</div>

## Get it

Download one and run it. No admin password needed.

| Download | Made with | Memory it uses |
|---|---|---|
| [**VitalsRustSetup.exe**](https://github.com/KumarRoushan9234/Vitals/releases/latest/download/VitalsRustSetup.exe) | Rust | about 5 MB |
| [**VitalsSetup.exe**](https://github.com/KumarRoushan9234/Vitals/releases/latest/download/VitalsSetup.exe) | C# | about 10 MB |

Same widget, cooked twice. Pick one; installing the other replaces it. Neither uses any video memory.

The installers are not signed, so Windows may warn you the first time. Changed your mind later? Remove it from Windows Settings, Apps. No hard feelings.

## Just a little project

I wanted to try Rust and was looking for a project to try it on, so I built the same little widget twice: once in C# and once in Rust. This is the result.

It is a basic project, made for the love of the game. No company, no grand plan. Just a tiny box that answers "why is my laptop so warm?" without opening Task Manager.

No ads, no account, no internet. It never phones home. It doesn't even own a phone.

## A day in the life

The hotter things get, the redder the box gets. A little bar fills up under each part as it works, and when something is properly cooking, it throbs at you. (Turn off "Animation effects" in Windows if you prefer it still.)

| An ordinary moment | Getting busy | Flat out |
|---|---|---|
| <img src="docs/img/calm.png" width="280" alt="Light load"> | <img src="docs/img/busy.png" width="280" alt="Medium load"> | <img src="docs/img/hot.png" width="280" alt="Full load"> |

RAM is red in all three because that laptop really was nearly full. Vitals does not sugarcoat.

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
| Have it there every morning | Nothing to do: it starts with Windows. Turn that off in **Settings**, **Start with Windows** |
| Tuck it away | Hover and press ✕. Vitals keeps running: click its tray icon, or open Vitals again, to bring it back |
| Say goodbye | Open the popup (right-click the tray icon if it is tucked away), then **Quit Vitals** |

It stays on top, sits just above your taskbar, drops to the bottom right when the taskbar hides, and hovering it never wakes the taskbar.

## Who's eating your PC?

Click the box. You get the ten hungriest apps, fewer on a short screen (click **CPU**, **Memory** or **GPU** to sort), your hardware under **This PC**, and a shortcut to Task Manager.

<img src="docs/img/panels.png" width="820" alt="The popup with This PC open, and with Settings open">

## Day or night

It follows the Windows light and dark setting.

<img src="docs/img/light.png" width="460" alt="Vitals in the light theme">

<sub>The screenshots are the real app with live readings; only the backdrops were added for looks.</sub>

## Build it yourself

For the C# one there is nothing to download: Windows already ships the compiler. If Rust is installed, the same script builds that version too.

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

Quit Vitals first. The C# app lives in `src`, the Rust one in `rust`, the installer in `installer`.

## How it works

Only what Windows already has in its pockets, with no extra libraries. Every 2 seconds it asks a few polite questions. Here they are in C#.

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

## What's next

I'm working on these now. Neither is ready yet.

- **Fan and temperature control.**
- **A Linux version.**

## The honest bit

- Made and tested on one Windows 11 laptop (64-bit). Your mileage may vary.
- No CPU temperature. Windows keeps it locked behind a driver and admin rights.
- No fan speed. This laptop only tells an administrator.
- With two graphics cards it shows the one with the most memory of its own. Tested on NVIDIA; a card that reports no temperature shows `—`.
- The Start menu and some full-screen games can draw over it. Even Vitals knows its place.
