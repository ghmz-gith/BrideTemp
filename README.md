<img src="docs/logo.png" width="96" alt="BrideTemp logo">

# BrideTemp

**Keeps a laptop around 82 °C or below, whatever you do with it. Games get their own automatic mode.**

BrideTemp is a small native Windows app written in Rust. It watches the CPU and GPU temperatures and gently lowers their clocks when they get too hot. When you close it, your original settings come back.

> **Works with Intel processors and NVIDIA graphics cards**, on Windows 10 and 11.
> Developed and tested on one laptop: Intel Core i7-10875H, GeForce RTX 2070 Super, Windows 11.

![BrideTemp window](docs/screenshot.png)

## Not only for gamers

BrideTemp runs in the background and protects the PC all the time, with no profile to choose:

- **Everyday use, office work, browsing:** the CPU stays at its base clock, with no turbo, so the PC stays cooler.
- **Long, heavy work** such as video editing, rendering, 3D, compiling or local AI: the CPU and GPU are slowed down smoothly before they overheat.
- **Games:** turbo is allowed while the CPU is cool enough.

**The trade-off:** outside full-screen apps, CPU turbo stays off. Rendering or compiling in a normal window is therefore cooler, but slower than with turbo.

Only League of Legends has been measured so far. The other uses rely on the same temperature control, but have no published numbers yet.

## What you need

**On most PCs, nothing extra to download.** No plugin, no .NET, no Visual C++ package, no Rust: everything is inside `BrideTemp.exe`.

| | Needed? |
|---|---|
| Windows 10 or 11, 64-bit | Yes |
| Intel processor | Yes |
| [NVIDIA driver](https://www.nvidia.com/drivers) | Only to control an NVIDIA GPU. Most PCs with an NVIDIA card already have it |
| [Core Temp](https://www.alcpu.com/CoreTemp/) | Only if BrideTemp says **"No CPU temperature"**. [What to do](#no-cpu-temperature) |
| Administrator rights | Yes, asked at launch |
| Rust and the Visual Studio C++ Build Tools | Only if you build the app yourself |

## What it does

- **Smooth throttling.** It aims for 3 °C below the limit (79 °C by default) and adjusts the clocks in small steps, instead of jumping between full speed and minimum speed.
- **Automatic game mode.** When a full-screen app is in front, CPU turbo is allowed as long as the CPU is cool enough, and the clocks get a higher floor.
- **The limit comes first.** At the limit (82 °C by default) it keeps lowering the clocks, even below the game floor. Turbo can still cause spikes of a second or two above the limit.
- **Your limits.** Set one limit for everything, or one for the CPU and another for the GPU, right in the window.
- **It learns.** After a spike, it stays below the clock that caused it. It tries again after about 1 minute if the CPU is cool, or 10 minutes if it is still warm.
- **Hands off your game.** It only reads the size, style and type of the front window. It never opens, reads or changes the game process.
- **Live graph.** The last 5 minutes of temperatures and allowed clocks, right in the window.
- **English and French.** Switch with one click.
- **Very light on memory.** It is written in Rust, which compiles to native code with no heavy runtime and no built-in browser. Measured with the window open: **about 3 MB of private memory** (about 20 MB with the Windows files it shares with other apps) and less than 0.1 % of the CPU. When it limits an NVIDIA card, a small helper adds about 20 MB, because of the NVIDIA library.
- **Small.** One file of about 0.5 MB. No installer, no driver, no network access.

## Measured in a real game

League of Legends against bots, same champion, maximum graphics, no frame rate cap, on the laptop below. The first 3 minutes are left out, then 14 minutes are counted without BrideTemp and 19 minutes with it.

| | Without BrideTemp | With BrideTemp 3.11.0 |
|---|---|---|
| **Average CPU temperature** | 94.5 °C | **67.9 °C** |
| **Highest CPU temperature** | 95.1 °C | **79.1 °C** |
| **Time at 82 °C or more** | The whole game | **0 seconds** |
| **Average GPU temperature** | 59 °C | **49.3 °C** |
| **Average frame rate** | **188 FPS** | 144 FPS |
| **1 % low** | **118 FPS** | 85 FPS |
| **Slowest frame** | **16 ms** | 27 ms |
| **Frames slower than 50 ms** | 0 | 0 |

![CPU temperature with and without BrideTemp](docs/temperature.svg)

![Frame rate with and without BrideTemp](docs/fps.svg)

**Check it yourself:** the [second-by-second data](docs/data/league-of-legends.csv) is in the repository.

So it costs about a quarter of the frame rate, for a CPU about 27 °C cooler. This is one game of each, on one laptop: expect different numbers on yours. Version 3.6.0 gave the same frame rate, but with spikes up to 87 °C.

## Compatibility

| | Supported | Not supported |
|---|---|---|
| **CPU** | Intel | AMD is untested |
| **GPU** | NVIDIA, with its normal driver | AMD and Intel GPUs are ignored |
| **System** | Windows 10 and 11, 64-bit | macOS, Linux |

With no NVIDIA card, BrideTemp only controls the CPU.

**Your hardware is not here?** [Help me add it](#help-bridetemp-support-more-pcs).

## Tutorial

### 1. Get the app

**Easy way:** download `BrideTemp.exe` from the Releases page of this repository, and put it in a folder you will keep, for example `C:\Program Files\BrideTemp`.

**From source:**

1. Install [Rust](https://rustup.rs). If it asks for the Visual Studio C++ Build Tools, accept.
2. Download this repository, then open PowerShell in its folder.
3. Run:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

`BrideTemp.exe` appears in the same folder.

### 2. Start it

1. Double-click `BrideTemp.exe`.
2. Windows asks for administrator rights. Accept: changing the GPU clock requires them.
3. If SmartScreen shows a warning, it is because the file is not signed. You can build it yourself from source instead.

### 3. Read the window

| Line | Meaning |
|---|---|
| **Max** | The two lists on the right set the temperature limits, one for the CPU and one for the GPU, from 65 to 95 °C. They apply at once and are saved |
| **CPU** | Temperature, highest value since launch (*peak*), power in watts, and the clock allowed right now |
| **GPU** | Temperature, highest value, and the clock allowed right now |
| **SSD** | Temperature and the maker's warning threshold. Watched only, never throttled |
| **RAM / Battery** | Memory used, battery charge and wear |
| **Grey lines** | The exact model of your CPU, GPU, SSD, memory and battery |
| **Graphs** | The last 5 minutes: temperatures on the left, allowed clocks on the right |
| **Last line** | Green: all good. It says *Game mode active* in game mode. Red: something to fix |

**Language:** the app follows your Windows language, in French or English. Use the small **FR / EN** button at the top right to switch.

### 4. Play

Start your game in **full screen** or **borderless**. Game mode turns on after 3 seconds and stays on for 15 seconds after you leave, so a quick Alt+Tab does not turn it off.

**Need a reminder?** Click **How it works** in the window for a short explanation:

![How it works window](docs/how-it-works.png)

Closing the window only hides it next to the clock. Double-click the BT icon to bring it back.

### 5. Start it with Windows (optional)

Tick **Start with Windows**. It then starts hidden, with no administrator prompt.

### 6. Stop it

Click **Stop throttling**. Your original power settings and GPU clock are restored.

## Settings (optional)

**Temperature limits:** choose them in the window, in the two **Max** lists. No restart needed.

**Everything else** is in a text file. Create `%LOCALAPPDATA%\BrideTemp\config.txt`, then restart BrideTemp. For example, 85 °C for the CPU and 75 °C for the GPU:

```ini
cpu_limit=85
gpu_limit=75
game_mode=on
log=off
```

| Name | Values | Default |
|---|---|---|
| `limit` | 65 to 95, in °C, for both the CPU and the GPU | `82` |
| `cpu_limit` | 65 to 95, in °C, for the CPU only | same as `limit` |
| `gpu_limit` | 65 to 95, in °C, for the GPU only | same as `limit` |
| `game_mode` | `on` or `off` | `on` |
| `log` | `on` writes temperatures and clocks every second to `journal.csv`, in the same folder | `off` |
| `core_temp` | `on` always reads the CPU temperature from Core Temp instead of Windows | `off` |

These are upper limits: BrideTemp aims 3 °C below them. The window title shows the limits in use.

## Troubleshooting

| Problem | What to do |
|---|---|
| **"launch as administrator"** | Close it and accept the administrator prompt at launch |
| **"No CPU temperature"** | Install and open Core Temp: [see below](#no-cpu-temperature) |
| **The CPU temperature never changes, or looks wrong** | Use Core Temp instead of Windows: [see below](#no-cpu-temperature) |
| **"no NVIDIA card"** | Install or update the NVIDIA driver, then restart BrideTemp |
| **Game mode does not turn on** | Use full screen or borderless. Browser windows are ignored on purpose |
| **The PC crashed while it was running** | Start BrideTemp again, then click *Stop throttling*. The original settings are saved on disk before any change |

### No CPU temperature

Some PCs do not give their CPU temperature to Windows. BrideTemp then shows this message:

![BrideTemp without a CPU temperature](docs/no-cpu-temperature.png)

It can read the temperature from **Core Temp**, a small separate app, free for personal use:

1. Download it from the [official site](https://www.alcpu.com/CoreTemp/). The ZIP version ("More downloads") needs no installation.
2. Open Core Temp and **leave it running**. You can minimize it.
3. BrideTemp finds it by itself within a second. The red message disappears.

Without any temperature, BrideTemp keeps the CPU at a low, careful clock, so the PC is slower.

**If Windows gives a wrong temperature**, add `core_temp=on` to [config.txt](#settings-optional) and restart BrideTemp. It will then only use Core Temp.

Core Temp is not part of BrideTemp and uses its own driver. If you play games with a strict anti-cheat, check that it is accepted.

**To uninstall:** untick *Start with Windows*, click *Stop throttling*, then delete `BrideTemp.exe` and the `%LOCALAPPDATA%\BrideTemp` folder.

## Why version 3 exists

I play League of Legends, and one day my screen froze for about 6 seconds while version 2 was running. I died, of course.

I could not prove the cause afterwards, but reading the code showed a serious flaw. A single second at 81 °C cut the CPU to 30 %, then it took more than a minute to recover:

![Clock after a one second spike](docs/spike.svg)

On my CPU, a 700 MHz cap leaves about a third of the speed it has without turbo. Version 3 replaces that logic, and this exact case is now a test.

## How it works

| File | Role |
|---|---|
| `regulator.rs` | Turns a temperature into an allowed clock. Follows the trend 3 seconds ahead to brake before the limit |
| `game.rs` | Detects a full-screen window |
| `cpu.rs` | Reads the Windows thermal counter, sets the clock limit and turbo through the Windows power plan |
| `gpu.rs` | Reads the temperature through Windows, limits the clock with NVIDIA's NVML library |
| `engine.rs` | One reading and one adjustment per second |
| `ui.rs` | The Win32 window and the tray icon |
| `graph.rs` | Draws the two live graphs |
| `lang.rs` | English and French |
| `core_temp.rs` | Reads the CPU temperature from Core Temp when Windows has none |
| `names.rs` | Reads the names of the CPU and the memory |

NVML runs in a separate helper process, so a slow driver never blocks the app. If BrideTemp is killed, the helper notices and gives the GPU its normal clocks back.

Run the tests with:

```powershell
$env:BRIDETEMP_NIVEAU='asInvoker'; cargo test
```

## Help BrideTemp support more PCs

I would love help with **AMD processors, AMD and Intel graphics cards**, and with tests on other laptops. **You do not need to code to help:** a test on your PC is already very useful.

**To test it on your PC:**

1. Play or work for 15 minutes **without** BrideTemp, then 15 minutes **with** it, in the same conditions.
2. Watch the temperatures, the frame rate and any freeze. A script records the numbers and builds the before/after table for you.
3. Send a [hardware report](https://github.com/ghmz-gith/BrideTemp/issues/new?template=hardware_report.md), even if the result is bad.

**To add new hardware:**

1. Fork the project and create a branch.
2. Run the read-only hardware check: it shows what is missing on your PC.
3. Change only the file for your hardware. The temperature logic stays the same:

| Hardware | File | To do |
|---|---|---|
| AMD CPU | `src/cpu.rs` | Check the temperature and the turbo clock |
| AMD GPU | `src/gpu.rs` | Read the temperature, set and restore the clock with AMD ADLX |
| Intel GPU | `src/gpu.rs` | The same with the Intel Graphics Control Library |

4. Run the tests, measure before and after, then open a pull request (merge request). The form tells you what to fill in.

**[Read the full guide](CONTRIBUTING.md)**: setup, commands, code to change, test protocol, what to watch, and safety rules.

I will carefully study **every pull request**, to make sure the tool stays safe and usable for everyone.

## Limits

- Tested on a single laptop. The simulations in the tests are simplified.
- Only one game was measured with and without the app. Early versions 3.0.0 and 3.3.0 stuttered in the same game (92 to 119 FPS, 6 to 10 slow frames per minute). Use 3.11.0 or later.
- Short spikes are still possible, above all on the desktop. The "peak 89 °C" in the screenshot above lasted one second, a minute before the game.
- Anti-cheat vendors have not reviewed it. Use it at your own risk.

## License

[MIT](LICENSE). Built by [Aymane Limam](https://aymanelimam.com), with AI agents.
