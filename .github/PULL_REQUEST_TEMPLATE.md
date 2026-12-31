## What this changes

<!-- One or two sentences. Which hardware does it add or fix? -->

## Test PC

| | |
|---|---|
| **PC model** | |
| **CPU** | |
| **GPU and driver version** | |
| **Memory** | |
| **Windows version** | |
| **BrideTemp version** | |
| **Limits used (CPU / GPU)** | |
| **Power mode and fan mode** | |
| **Room temperature (roughly)** | |

## Hardware check

Content of `test.txt`:

```text

```

## Before and after

**Game or task, settings, resolution, frame rate limit:**

<!-- Paste measurements/report.md here, or fill in the table by hand. -->

| | Without BrideTemp | With BrideTemp |
|---|---|---|
| Minutes counted | | |
| Average CPU temperature | | |
| Highest CPU temperature | | |
| Average GPU temperature | | |
| Highest GPU temperature | | |
| Average frame rate | | |
| 1 % low | | |
| Frames slower than 50 ms | | |
| Slowest frame | | |
| Duration of the task (render, export...) | | |

## Checks

- [ ] `cargo test` passes
- [ ] No freeze (if there was one, when and how long?)
- [ ] The temperature looks right compared with another tool
- [ ] The PC gets its normal speed back after *Stop throttling*
- [ ] It still works after sleep and after a restart
- [ ] The original settings come back after a forced close in the Task Manager
- [ ] No kernel driver, no network access, nothing touches the game process
- [ ] Intel + NVIDIA still work, or I could not test them (say which)

Problems or doubts:
