# Contributing to BrideTemp

Thank you for helping! The goal is simple: **make BrideTemp work well on as many PCs as possible.**

You can help in two ways:

- **You do not code:** [test it on your PC](#test-protocol) and send a hardware report.
- **You code:** [add support for new hardware](#add-new-hardware) and open a pull request.

I am the maintainer, and **I will carefully study every pull request**, because each change must keep the tool safe and usable for everyone. If something is missing, I will tell you what to change.

## Set up the project

1. Install [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.
2. Fork the repository, clone your fork, then create a branch:

```powershell
git clone https://github.com/YOUR-NAME/BrideTemp.git
cd BrideTemp
git checkout -b amd-gpu
```

3. Run the tests. They change nothing on your PC:

```powershell
$env:BRIDETEMP_NIVEAU='asInvoker'; cargo test
```

4. Build the app. This creates `BrideTemp.exe` in the project folder:

```powershell
Remove-Item Env:BRIDETEMP_NIVEAU -ErrorAction SilentlyContinue
powershell -ExecutionPolicy Bypass -File build.ps1
```

Code comments are in French for historical reasons. **You can write yours in English.**

## Add new hardware

### First, see what already works

Open PowerShell **as administrator** in the project folder. This check only reads, it slows nothing down:

```powershell
Start-Process .\BrideTemp.exe "--test `"$PWD\check.txt`" --lecture" -Wait; Get-Content check.txt
```

Each `FAIL` line shows a part that your hardware needs.

### Where to change the code

You should not need to touch the temperature logic. Each piece of hardware only has to do three jobs: **read a temperature, set a maximum clock, give the original settings back.**

| I want to add | File | What to change | Where to start |
|---|---|---|---|
| **AMD CPU** | `src/cpu.rs` | `turbo_clock` uses the value that Windows logs at startup. Check that it is right on your CPU. If the temperature is missing or wrong, try Core Temp first (`core_temp=on`) | `Limiter` uses the Windows power plan, so it may already work. Test it first |
| **AMD GPU** | `src/gpu.rs` | `Sensor::open` keeps only cards named "NVIDIA". Then add AMD next to `Nvml` and `max_clock` | [AMD ADLX](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX), the official library |
| **Intel GPU** | `src/gpu.rs` | The same places as for AMD | [Intel Graphics Control Library](https://github.com/intel/drivers.gpu.control-library) |
| **Another Intel CPU or NVIDIA GPU** | Maybe nothing | Run the test protocol first | A report alone is already very useful |

### What each function must do

- **Read the temperature:** return degrees Celsius, or `None` if it is unknown. Never invent a value.
- **Set the clock:** receive a maximum in MHz. It must return quickly: a slow driver must not block the app.
- **Restore:** give the original settings back, even after a crash. The CPU saves them to disk before any change. The GPU uses a separate helper process that frees the card when BrideTemp disappears. Please keep both ideas.

### Rules that keep everyone safe

- **No kernel driver.** They can trigger antivirus and anti-cheat software.
- **Never touch the game process**, and no network access.
- **Never raise** the power, voltage or clocks above the factory settings. BrideTemp only lowers them.
- **Load vendor libraries at runtime**, from the system folder, like `nvml.dll`. The app must still start on a PC that does not have them.
- **Do not break Intel and NVIDIA.** If you cannot test them, say so in your pull request.
- Add a test when you change some logic, and avoid new dependencies.

## Test protocol

### Before you start

- Plug in the laptop, put it on a hard, flat surface, and do not move it between the tests.
- Keep the same room, power mode, fan mode, graphics settings and frame rate limit for every test.
- Close downloads, recorders and other heavy apps.
- Turn off any other tool that limits temperature or clocks.

> **Stop the test at once** if the PC smells hot, shuts down, shows visual glitches, or if a temperature stays above the maximum given by the manufacturer. No report is worth a broken PC.

### Step 1: check that throttling and restoring work

As administrator, with BrideTemp closed. This one **really slows the PC down for a few seconds**, then puts everything back:

```powershell
Start-Process .\BrideTemp.exe "--test `"$PWD\test.txt`"" -Wait; Get-Content test.txt
```

The last line should be `ALL GOOD`. If not, put the whole file in your report.

### Step 2: get ready to measure

1. Download the PresentMon **console application** from its [official page](https://github.com/GameTechDev/PresentMon/releases) and save it as `tools\PresentMon.exe`.
2. Add this line to `%LOCALAPPDATA%\BrideTemp\config.txt` (create the file if needed):

```ini
log=on
```

### Step 3: play without, then with BrideTemp

Play the same game, the same way, for **at least 15 minutes each time**. The first 3 minutes are ignored, because the PC is still warming up.

1. **Without:** close BrideTemp with *Stop throttling*. As administrator, run the command below, then start the game. Close the game when you are done.
2. Let the PC cool down for 10 minutes.
3. **With:** start BrideTemp, run the same command, then play again.

```powershell
powershell -ExecutionPolicy Bypass -File tools\measure.ps1 -Game "game.exe"
```

The script finds out by itself whether BrideTemp is running. **One pair is enough for a report. For a pull request, please do two pairs**, the second one in reverse order (with, then without).

Some anti-cheat software may not like recording tools. If you are not sure, use a game without anti-cheat, or an offline game.

**Not a gamer?** Time the same video export, 3D render or compilation without and with BrideTemp, and note the highest temperatures shown in the window.

### Step 4: create the report

```powershell
powershell -ExecutionPolicy Bypass -File tools\measure.ps1 -Report
```

It prints the before/after table and saves it in `measurements\report.md`.

### What to watch during the tests

| Watch | Good | Report it |
|---|---|---|
| **CPU and GPU temperature** | Close to the limit or below, with spikes of a second or two | Stays above the limit for more than 5 seconds |
| **Sensor** | Moves with the load | Stuck, empty, or very different from another tool such as HWiNFO |
| **Frame rate** | Lower but stable | Big drops, or a frame rate that never comes back |
| **Freezes** | None | Any freeze, even a short one. Note the time |
| **Allowed clock in the window** | Changes in small steps | Jumps up and down all the time, or stays at the minimum when the PC is cool |
| **After *Stop throttling*** | The PC gets its normal speed back | It stays slow |
| **After sleep, and after a restart** | Still works | Error, or wrong clocks |
| **BrideTemp itself** | A few MB of memory, almost no CPU | Memory that keeps growing |

If your change touches throttling, also **end `BrideTemp.exe` in the Task Manager while it is limiting the PC**. The GPU must get its clocks back within a few seconds. The CPU must get them back after you start BrideTemp again and click *Stop throttling*.

## Send your work

**A report only:** open a [hardware report](https://github.com/ghmz-gith/BrideTemp/issues/new?template=hardware_report.md). Bad results are as useful as good ones.

**Code:** open a pull request (merge request) and fill in the form. Before you send it:

- [ ] `cargo test` passes
- [ ] The two `--test` checks were run on the new hardware
- [ ] The before/after table is included, with real numbers
- [ ] The original settings come back after stopping and after a forced close
- [ ] One pull request adds one thing only

Please never estimate or round a result to make it look better. A slower frame rate is not a reason for refusal, but it must be written down.

By contributing, you agree that your code is published under the [MIT license](LICENSE).
