# Task Manager handoff · December 17, 2026

The stopping point is [0.2.10](https://github.com/larsbrubaker/TaskManager/releases/tag/v0.2.10).
All 14 sidebar destinations and Settings are available. Rust Apps Launcher installed
the universal macOS build. Its signature verified and two live snapshots reported
healthy. Windows and Linux packages were built in CI. Disk space analysis belongs
to HDTreeMap in Launcher and is intentionally outside Task Manager.

## Known issues

1. **Idle CPU exceeds the target on the test Mac.** At one sample per second,
   the Apple M5 sampler alone used 20.83 ms of CPU time per sample after warm-up,
   about 2.1% of one core. The whole app target is under 1% with animation off.
   Recheck with `TASKMANAGER_STATS=1 taskmanager --dump-snapshot 9` in a release
   build, exclude the first sample and record process count. Profile process
   collection first. Also measure the whole app with animation off before closing.
2. **Settings can jump on resize in 0.2.10.** Resizing while scrolling back from
   About to Appearance could shift a visible row 76 pixels. Commit
   [6db8b1c](https://github.com/larsbrubaker/TaskManager/commit/6db8b1c8fc91dcb939c937a7ed1e1c666f0d1d1b)
   fixes this on main. Include it in the next routine release. The regression
   test covers both directions and the bottom scroll limit.

## First check on resuming

Verify the reported once-per-second stutter in the installed app with live data.
Watch Performance → Logical CPUs and Processor across several sample boundaries,
including while moving the pointer. Compare with TMOG on the same display.
Measure normal frame presentation with animation at 60 fps and sampling at 1 s.
Check for long gaps between readings as well as average frame time under 10 ms.
Screenshot mode forces redraws and cannot establish normal playback.

For comparison, the 0.2.10 offscreen Metal run with 128 simulated CPUs took
13.31 ms for the first Processor frame. All 2,360 between-sample frames across
the two views stayed under 16.67 ms. Reproduce with
`cargo run --release -p taskmanager-native --example gpu_pages -- --2x --many-cores --bursty --full-slide`.

## Remaining platform work

- Windows needs physical GPU and multi-group CPU coverage, desktop verification
  of taskbar icons and Settings, and live logon task switch checks. Remaining
  startup sources and hardware counters are tracked in the [plan](PLAN.md).
  Classic non-MSI uninstallers still open Windows Settings.
- macOS login agent behavior needs verification across a real sign-in.
- Verify system service controls and interactive package authorization on
  appropriate physical desktops with disposable test services and packages.
- One local PowerShell startup policy test exited without diagnostics. The full
  suite passed on rerun with three test workers (1,042 tests). Investigate if it
  recurs. There is no confirmed startup policy defect from that result.
