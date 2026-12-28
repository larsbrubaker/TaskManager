# Changelog

All notable changes to TaskManager are documented here.

## Unreleased

- Processes and Users work from the keyboard. Arrow keys, Page Up, Page Down, Home and End move through the list, Left and Right close and open groups and tree branches, and Enter opens a process's Properties.
- Tab stops at the process list once.
- The current row stays in view when Properties opens or the window gets smaller.
- Clicking a group header in Processes deselects the process, as it already did in Users.
- Screen readers can read the Installed Apps list. Each app is read with its size mark, name, package and size, and can be marked and selected from the screen reader. The Name and Size headers sort the list, and the size mark header clears the marks.
- Screen readers can read the lists in Processes and Users. A row is read with what its columns show, a missing reading with the name of its column, and groups and tree branches say whether they are open. From the screen reader, processes can be selected, groups opened and closed by pressing them and tree branches by pressing their name, and the headers sort the list.
- Sorting Users by PID orders the users too, each by the first of its processes. They stayed in name order before.
- In Installed Apps, Processes and Users, screen readers say which column the list is sorted by and in which direction.

## 0.2.10

- Performance and Processor draw solid per-core graphs faster on the GPU, especially when opening a large CPU grid.
- Settings → Graphs keeps the preview and all seven controls visible together at 800 × 600.
- macOS uses less CPU time to collect hardware readings at the same sampling frequency.

## 0.2.9

- Flight Recorder and sensor ranges open with the same minute of simulated activity as the other demo pages. New recordings begin when you press Record.
- Graphs keep moving when you hover during replay or inspect compressed history. In Flight Recorder, clicking a graph seeks to the sample highlighted on the last visible frame.
- Turning off Color by resource in Settings now gives live and replay meters the same monochrome appearance as their graphs.
- Processor charts resize with the window and keep core and engine readings legible in compact layouts.
- Drivers aligns its summary rings and fits the counts to the available space.

## 0.2.8

- Live graphs move smoothly into the next sample after a late reading.
- Energy and Thermals use the available window height. Power, temperature and fan charts follow the active theme.
- Settings previews match the colors of Performance graphs and keep the selected reading in place when switching themes.
- On Windows, Startup Apps lists the executable paths for sign-in tasks that run several programs. These tasks are read-only.
- The optional TASKMANAGER_STATS report separates elapsed time and CPU time for each sampling step.

## 0.2.7

- Linked graphs and their readouts now use the same animation time, keeping the inspection markers aligned on slow frames.
- Settings remembers the source for each graph across restarts. The Settings page and floating window keep separate choices.
- On Windows, Startup Apps shows eligible scheduled tasks triggered by any sign-in. These entries are read-only.
- On macOS, TaskManager reuses the process list buffer and retries the read if the list outgrows it.

## 0.2.6

- Live readings appear on the first frame that lays out a new sample. This reduces extra redraws when animation is off.
- Performance → NPU gives the core grid more room in larger windows. When power readings are available, the chart shares that space.
- Task Manager reuses the same process table storage for CPU and disk rate calculations. Missing readings still leave gaps in each counter independently.
- On Apple silicon, temperature monitoring reuses discovered sensors between scans and checks again when a scan returns no sensors.

## 0.2.5

- Performance → Memory shows RAM pressure history on macOS. Settings → Graphs → Memory now previews system pressure, including CPU and I/O wait where available.
- Graph readouts stay beside the pointer while the marker follows the closest sample.
- The Settings preview grows in taller windows. Resizing keeps the selected section in view.
- macOS collects the process list in one snapshot and checks process start times before applying task counters.

## 0.2.4

- macOS collects live network counters without reloading interface details every second.
- CPU charts spread drawing work across frames to reduce pauses when readings arrive. Idle cores reuse their graphs while the cursor keeps moving.
- Hovering over a live graph now follows the nearest visible reading. Linked charts and CPU labels stay in sync as new samples arrive.
- Settings → Graphs → Sample spacing explains how the selected scale and compression affect the preview.

## 0.2.3

- Graphs give recent readings more room on the right. Choose Even spacing in Settings → Graphs → Pixels per update to use a uniform scale.
- CPU, disk and network controls keep working while live readings refresh.
- Removed Disk Space and folder scanning. Disk activity and benchmarks remain available. Older profiles that opened Disk Space now open Summary. Older recordings retain their scan data.

## 0.2.2

- CPU graphs reuse matching history across samples to reduce pauses as new readings arrive.
- GPU and Neural Engine graphs grow with the window while keeping device statistics visible.
- Settings reopens at the last section, graph and device. The page and dialog remember their own selections.
- Performance device cards and Energy ranking buttons respond even when live readings refresh during a click.

## 0.2.1

- Live graphs scroll for the full sample interval, including while you inspect individual CPU histories. Reduced motion still shows new readings immediately.
- Performance starts with logical CPU graphs where available. Larger windows give the graphs more height. TaskManager remembers your page, device and CPU view across launches.
- CPU grids reuse unchanged parts of the trace to speed up high-resolution displays.
- Disk Space shows scan completion times. Performance and Settings can plot average disk queue depth.
- Settings keeps its controls accessible during resize and lets you retry a failed global shortcut.

## Earlier releases

### Added
- The workspace: `taskmanager-core` (readings, formatting, fonts and icons, widgets),
  `taskmanager-native` (the `taskmanager` desktop binary on agg-gui-shell) and
  `taskmanager-wasm` (the browser shell on agg-gui-web-shell).
- A window titled TaskManager (1242 x 791 by default, at least 1100 x 700);
  `TASKMANAGER_SCREENSHOT=out.png` captures one frame and exits.
- `Reading<T>` (a measured value, or Unavailable / Unsupported) and the formatting of
  sizes, rates, percentages, temperatures and durations.
- CI on Linux, macOS and Windows plus a wasm32 check; `scripts/pre-commit-check.{sh,ps1}`;
  launchers `run-mac.command`, `run-windows.cmd` and `run-linux.sh`.
