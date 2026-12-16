# TaskManager

A native task manager and system monitor for macOS, Windows and Linux, built in Rust on
[agg-gui](https://github.com/larsbrubaker/agg-gui). The native app samples your machine
in the background. Missing readings appear as unavailable or a dash. The WebAssembly
[demo](https://larsbrubaker.github.io/TaskManager/) and native `--demo` mode open with a minute of simulated
activity and continue sampling once per second by default.

![TaskManager in dark mode showing CPU, process, memory and device activity on the simulated machine](docs/summary.png)

TaskManager is a clean-room implementation of the design of
[TMOG](https://tmog.org) (Task Manager OG); it contains no TMOG code. See
[`docs/PLAN.md`](docs/PLAN.md) for the clean-room rules, the screens and the milestones.

## Status

Use the button beside the page title to hide or show the sidebar. Click again during
the slide to reverse it. Page content fades in over 210 ms. Opening Settings
moves the highlight to the footer with a crossfade. Floating Settings keeps
the current page highlighted too. Choose Off under Settings → Appearance → Animation rate
for instant changes.

Use these shortcuts while the desktop window is active.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Open Settings | Cmd+, | Ctrl+, |
| Show or hide the sidebar | Cmd+B | Ctrl+B |
| Select the current page’s search text | Cmd+F | Ctrl+F |

Settings remembers your section and graph source separately for the page and the floating window. Section names fit at 800 × 600 in English and Spanish.
The highlight slides and changes width to fit the destination. When the
names no longer fit, hover over a section icon to see its name.

In Settings, Page Up and Page Down move one section at a time. Home and End
jump to the first and last sections. Escape dismisses an open menu first,
then closes the floating panel or returns to the previous page.
When you return, Task Manager restores your search, sort order, grouping,
process list position and the completed disk scan you were exploring.
Changing pages or switching between live and recorded data resets these
view choices. Pending confirmations never reopen.

All 15 sidebar pages have working views. Coverage varies with the OS and the counters available to the current user.

- **Summary** shows recent activity and the busiest processes that fit in the window. Click a process to
  inspect it or a resource card to see its history.
- **Performance** opens with logical CPUs when available. You can also select
  overall use, core classes or NUMA nodes. Hover over a group
  heading to see its logical processor indices. Hover over a graph to compare
  every core, class or node at the same instant. The header shows the selected
  processor’s utilization and kernel time, with the sample range for compressed
  averages. Move off the graph to return to live values. TaskManager restores your page,
  Performance device and CPU view on launch. When a selected
  device is out of view, the list scrolls with the highlight. Scroll manually
  to interrupt the move. Disk and network
  headlines show the higher of the two transfer rates. Open Disk Space or
  Connections from those charts.
  CPU and System Info show package count and virtualization where reported.
  On Linux, the inventory records the frequency driver, governor and power
  preference separately. Each lists all distinct values when every logical
  CPU reports the field. These are inventory readings, saved with recordings.
- **Memory** in Performance charts pages swapped in and out on macOS and Linux
  when available. macOS and Linux with zswap also chart compression.
  On macOS, Page reuse shows how many inactive pages returned to active
  use and how many purgeable pages the system discarded. Windows and macOS show
  page I/O. Page faults show the total alongside one subset, copy-on-write
  (COW) on macOS and Windows or
  major faults on Linux. Windows and Linux also chart committed memory
  and its changing limit. The graph allows for Linux overcommit and the
  Windows graph includes the peak since boot in both Performance and Settings. Counts cover one sampling interval. Hover over
  any memory chart to compare the same instant across all charts. A gap
  means a measurement is missing, while zero means no activity. Recordings
  without these counters keep the full-height memory graph. The legend
  preserves exact event counts. A ≈ marks large historical values where the
  chart can lose precision.
  On macOS and Linux, Page lists shows how much RAM the system classifies
  as active or inactive. Inactive pages still occupy memory. These categories
  overlap with the breakdown by backing and should be read separately.
  On Macs with memory tagging, Tagged pages compares tagged data in RAM
  with tagged data in the compressor. Both lines use the original page size.
  These pages already count toward other memory totals.
  On macOS, Free pages separates unused RAM from speculative pages,
  which hold data read ahead from disk. These pages can be reclaimed.
  On macOS, Memory cache compares the total cache with the portion that
  apps allow the system to discard. Hover to compare both at the same instant
  as the other memory charts. Page backing compares anonymous RAM with file-backed RAM.
  Anonymous RAM includes purgeable pages. The App memory figure excludes
  those pages and Cached includes them. These are two ways of grouping
  the same memory, so adding the four values would double-count it.
  The header shows RAM type and configured transfer rate when available.
  The small bars count populated sockets, without implying physical positions.
  macOS uses System Profiler. Windows reads SMBIOS and Linux reads the DMI
  table when permissions allow. Only hardware details shared across populated
  modules appear as machine-wide values. No serial numbers are saved.
- **System pressure** on Linux shows the percentage of time at least one task
  waited for CPU, RAM or I/O over the last ten seconds (PSI). Summary shows
  the highest severity. A resource becomes elevated at 10% and critical at
  40% or when all active tasks stall for 10%. Click the tile and scroll
  down in Memory to inspect pressure alongside page activity. Systems without
  CPU and I/O readings retain the RAM tile. At narrow widths Summary stacks
  transfer rates and moves process IDs and memory below process names.
- **CPU demand** appears on the Summary CPU card and beneath overall utilization
  in Performance. Windows reads Processor Queue Length, the number of threads
  waiting to run. Linux reports runnable threads from `procs_running`, including
  those already executing. These are instantaneous counts. Hover over any
  of the CPU overview charts to compare readings at the same sample.
- **Load average** compares system load over 1, 5 and 15 minutes on macOS
  and Linux. A brief spike affects the one-minute line most. The values
  are counts averaged over time and can exceed the number of CPUs.
  Linux includes tasks in uninterruptible sleep, such as some I/O waits.
  Missing samples leave gaps. Older recordings without load data omit the chart.
  To check the native readings against the operating system, run
  `TASKMANAGER_CHECK_LOAD=1 cargo test -p taskmanager-native live_load_average`.
- **CPU** on Windows uses PDH privileged time for the kernel overlay on
  logical processors. Kernel readings are omitted when multiple processor
  groups make the mapping ambiguous. Set `TASKMANAGER_CHECK_PDH=1` on Windows
  to test paging, CPU queue and per-processor counters against live samples.
- **Storage** in Performance charts bytes and completed operations per second
  on separate scales. Hover over any disk chart to compare reads, writes,
  active time and response time at the same sample. Older recordings and
  drives without operation counts omit the IOPS chart. On macOS, IOKit supplies physical drive
  models, capacity, byte counts and completed operations per second (IOPS).
  Drives with operation counts show average read and write sizes for the
  current interval. Select **Request size** above the graphs to compare their
  histories against throughput. Select **IOPS** to return to operation rates.
  A direction with no completions has no average. macOS
  also shows cumulative read and write errors and retries when the driver
  reports them. The totals belong to the device and can reset on reconnect.
  Both disk and network charts expand to use extra window height.
  Mean response time covers completed reads and writes. Idle intervals leave
  gaps. The activity chart requires a separate busy-time measurement.
  Linux (sysfs) and Windows (PDH) show average queue depth across each interval
  alongside the in-flight count at the sampling instant. If discovery fails,
  Performance falls back to mounted volumes. Summary and Performance meters
  share the activity scale when available and otherwise show transfer rates.
  Disk Space continues to scan mounted volumes and folders.
- **Network** in Summary shows the busier direction as a percentage of its
  reported link speed. Performance separates receive and send, including
  different upload and download capacities. Link speeds come from the device
  inventory and can change when the connection renegotiates. On macOS the
  kernel reports one line rate for both directions. Wi-Fi rates can change
  between inventory refreshes. If only one transfer rate is available,
  Performance names that direction in the headline. Without a link
  speed, the meter scales to recent traffic. The graph always uses that
  adaptive scale. Disk and network chart labels move with the traces as the
  scale changes. Settings → Graphs controls dashed lines and compression.
  The labels along the bottom show how many samples each column represents.
  When packet counters are available, hover over either network graph to
  compare bytes and packets per second at the same instant. Select **Packet size**
  to see average bytes per packet in each direction. In small windows the disk
  and network tabs use the shorter label **Size**. The totals below
  show packet counts, errors and drops in each direction. Drops count packets
  the local interface discarded. These cumulative readings cannot tell you
  how many packets arrived at the destination. A zero means the interface
  reported no drops. Older packet recordings show Unavailable for both counts.
  Choose **Multicast** to compare multicast packets per second with throughput.
  The Settings preview separates the two directions. macOS supplies both
  counters and Linux supplies receive only. Recordings preserve the totals
  and use elapsed capture time for rates. Counter resets leave gaps.
  On Linux, Task Manager looks up addresses during inventory refreshes and
  reads traffic from `/proc/net/dev`. If that file is inaccessible, it uses
  the counters available in `/sys/class/net`. A missing byte count breaks
  the rate history for that direction until two readings are available.
  Older recordings with byte counts alone keep the single throughput graph.
- **NPU** in Performance shows the share of each sampling interval that the
  neural processor was active. Average and peak use the individual readings
  in the selected history window. In the demo and single-NPU recordings
  with a Neural Engine power sensor, hover over either graph to compare
  activity and watts at the same instant. The hardware block count describes
  the device. It does not indicate how many blocks are currently powered.
  On Macs that report Neural Engine cores through IOKit, Performance and
  System Info show the physical core count. When only inventory is available,
  the numbered cells count cores. Summary and Settings omit the activity graph.
- **GPU** in Performance links utilization, engine and memory histories.
  Hover any chart to compare the same sample across the adapter. Drivers with
  separate accounting show dedicated and shared memory on independent byte axes.
  Click the GPU meter in Summary to jump there. On macOS, supported drivers expose renderer
  and tiler activity and system memory in use. Linux DRM drivers exposing
  `gpu_busy_percent` also show VRAM usage and capacity when available.
  On Windows, the busiest engine sets the overall percentage. Separate plots
  show the busiest engine in each reported category. Performance and the
  Settings preview show usage against each reported limit. The shared limit
  is how much system RAM the adapter can use. It does not reserve that RAM.
  Meter animation stops across gaps and limit changes. Driver support varies, and the first interval
  establishes a baseline for activity.
- **Processes** supports sorting, grouping, a collapsible tree and search by name,
  owner or PID. Before selection, the two lists below the table rank measured CPU
  and memory use among matching rows in open groups. Choose **Faults/sec**
  to rank by recent page faults. Click a result to inspect it. Properties shows
  the lifetime count and the rate between successful consecutive readings of
  the same process. A page fault can be resolved without disk access.
  From **Faults/sec**, choose **COW/s** on macOS or in the demo to rank
  copy-on-write faults. On Linux, **Major/s** shows faults that required I/O.
  Click either fault reading in Properties to switch between that subset and
  all page faults. Recordings retain the counter type and sampled rate.
  Older recordings without the extra counter show only the total and overall rate.
  On macOS and in the demo, choose **Switches/sec** to see which processes
  switch execution context most often. The count includes all threads in a
  process. The bars compare each result to the highest matching value.
  Hover over the rate in Properties for the lifetime total. A dash
  means the rate could not be measured across consecutive samples.
  Summary, Processes and Users load icons for visible apps in the background.
  The badge fades into the app icon as it arrives. Turn off motion to switch
  immediately. Rankings and details keep the same artwork as the table when
  rows move. In Summary, hover over a dash in the process memory column to
  see why the reading is missing. A measured zero appears as 0 B.
  Demo and replay use badges without reading local artwork. Right-click a process
  here or under Users to inspect it or copy
  its path when available. With the table focused, Delete requests a normal
  exit where supported. End task and Force quit require confirmation and recheck process
  identity. On Windows, Close window asks one visible application window to close.
  The app may ask to save changes, stay open or have other windows. Force quit
  is always a separate confirmation. Properties shows start time in UTC,
  elapsed time at the sample and meters for available energy, GPU and NPU
  readings. User CPU and Kernel CPU show how much processor time a task
  has spent in each mode since launch. Their meters show shares of that
  total. Hover over a time for the full duration in seconds, or over the
  Processor total for the breakdown without opening Properties. Older
  recordings retain the original total alone.
  On macOS and in the demo, click either CPU time in Properties to see
  lifetime Unix and Mach system-call counts. Click either counter to
  return to CPU time. The switch appears when the sample includes calls.
  Click either disk total to see how many messages the task received and
  sent since launch on macOS or in the demo. Click again to restore byte
  totals. The two pairs of counters switch independently.
  On macOS, readable processes report current and lifetime peak
  physical footprint together. Linux and Windows show peak resident memory
  and page faults when readable. Windows private memory is private commit.
  Linux Properties shows anonymous RAM and private anonymous swap when
  available. Select either value to see resident file mappings and shared
  memory. Hover over a value for the exact byte count. Swap excludes shared
  memory and is separate from resident usage.
  Choose the display font in Settings. Hover over private memory or I/O
  totals for exact byte counts. Copy path copies the displayed executable path.
  Reveal executable checks that the live process and path still match before
  asking the desktop file manager to show it.
- **System Info** groups hardware and OS details by category. Reload refreshes
  the inventory without clearing history. Export saves all categories as plain
  text or JSON, including any computer name, network addresses and device IDs
  shown. Review these before sharing the file. Playback exports recorded facts.
- **Users** groups processes by owner. These groups can include background accounts.
  Login sessions shows a snapshot of records visible to your account. Use Refresh
  to check again, or Previous and Next to browse terminals. Refresh keeps the
  current record visible until it succeeds, then shows the first record in the
  new report. If it fails, you can still browse the previous records.
  A dash means no matching
  login was visible. Expanding a group shows its processes. Selecting a process
  opens its details. Click an owner again to return to login records.
  A plus sign marks a partial total. Summed memory can include shared pages more than once.
- **Processor** compares CPU classes side by side, with a kernel trace and
  a graph for each logical CPU. Click a class or GPU panel to inspect it in
  Performance. On supported Apple silicon, **Cluster active** shows the share
  of time a cluster spent outside idle. A single busy core can keep its cluster
  awake while average utilization stays low. The demo simulates cluster activity.
  GPU and media cards share the timeline. Driver video queues show utilization.
  On Macs with IOReport SOC Floor counters, **Time above VMIN** measures the
  percentage of each interval that a media block requested a voltage floor
  above minimum. This can remain high after encoding ends. Power & Freq tracks
  the range per block. Flight Recorder shows the highest share across blocks
  when video queue utilization is unavailable.
  The demo simulates renderer, tiler, video decode and video encode activity.
- **Startup apps** filters launch definitions by state. Choose **Editable** to
  see which items support changes. Click a count card here or in Services to
  filter the table. Click it again or choose Inventory to clear the category
  while keeping your search. On macOS the switch changes
  the launchd setting for eligible login agents in your current login domain.
  On macOS and Linux the details pane shows the program on the left and
  its startup file on the right. Hover over either to see the full text.
  Confirm the named item in the details pane. The setting applies to future launches
  and leaves running jobs alone. Task Manager checks that the same definition
  still has the requested state. After a failed change, **Last known state**
  marks the previous readings. Choose **Refresh** before trying again.
  System daemons, Apple agents, ambiguous labels
  and unavailable settings are read-only. The command column shows the program
  without arguments. On Linux, Startup apps shows the configured XDG preference.
  Desktop-specific conditions can still prevent a launch. Disabling a system entry
  adds an override in your own autostart folder. Re-enabling removes that override.
  For writable user definitions, TaskManager edits startup flags. Minimal overrides
  created by other tools are read-only. On Windows, select **Logon tasks**
  to review and switch existing Task Scheduler entries for your account. Only
  visible, non-elevated tasks with one enabled sign-in trigger and one program
  qualify for changes. Tasks with additional triggers show their count and stay
  read-only. Search for **triggers** to find them. Check the task folder and
  program separately before confirming a switch. Task Manager rechecks the definition before changing the switch and
  verifies the result. It does not launch the program. For Registry, Startup
  folder and Other, choose **Windows Settings**. Registration alone does not
  establish whether a program is enabled. Task Manager checks the personal
  and shared Startup folders for shortcuts, executables, batch files, web
  links, ClickOnce files and Windows scripts missing from the Windows report.
  Task Manager checks account IDs when available so another user’s command cannot hide your file.
  An ambiguous match keeps the Windows entry and marks the folder count with a **+**.
  The scan includes hidden files with recognized extensions. Search for
  **Executable** to find EXE and COM files, or **Windows script** for
  VBScript (VBS and VBE), JScript (JS and JSE) and WSF files. WSH settings
  appear separately. The extension identifies the format. It does not
  establish whether Windows runs the file. Task Manager reads names and
  paths without opening files or following links. Select a recognized file
  and choose **Copy path** to copy its full path, including the extension.
  When Windows reports a command for a uniquely matched Startup file,
  use **Show command** and **Show path** to switch between them. You can
  search for either. **Copy path** always copies the file in the Startup
  folder, even when the command is showing.
  The **MSIX / AppX** filter lists
  startup tasks declared by your packaged apps. Select a row for the package,
  application and task identifiers. Use **Windows Settings** to check its
  current state. An unreadable manifest leaves the other sources available.
  In a **Partial list**, `1+` means at least one entry was found, `—` means
  no count was available and `0` means the source was checked and empty.
  Share rings disappear as soon as the total becomes uncertain. When a
  complete listing returns, they fade in together at their measured values.
  Startup and Services filter highlights
  reverse smoothly when you change your selection mid-transition.
  Row details fade in as the highlight moves. Confirmation prompts and buttons
  stay fully visible. When Refresh finds several switches have changed, each
  moves from its previous position, even if the rows have been reordered.
  In the demo, changes last for the simulated session. Replay is always read-only.
- **Services** shows the manager, description or executable, state and PID. Right-click
  a controllable job or use its details buttons to start, stop or restart it. The
  switch offers the action matching its current state. Confirm the named job
  before the request goes to the service manager. Controls apply to verified
  user launch agents on macOS, eligible user units on Linux and services your
  current Windows account can control. A manager may relaunch a stopped job.
  Check the returned state or use Refresh. Startup settings stay unchanged.
  Refresh keeps the selection when exactly one job matches the name and
  manager, even after its PID changes. It cancels any pending confirmation.
  In replay, controls are hidden. After a failed refresh the last good inventory
  stays visible. Startup changes, service controls and app removal become
  available again after a successful refresh on the affected page.
- **Installed Apps** lets you search, sort by name or size, and mark rows to
  compare their combined size. Select one app to see its details. Icons come
  from macOS, registered Windows applications on fixed drives, or PNG, SVG and XPM
  files for Linux launchers. A badge stands in for unavailable artwork and
  for recorded apps. Windows uses registered size estimates. On
  Debian and RPM-based Linux systems, launchers owned by an installed package can
  show its version and size. Shared packages count once in the marked total.
  A dash means a size was unavailable. On macOS,
  choose Uninstall for an eligible bundle, check any related files you want
  to include, then review and choose Move to Trash. Only the selected app and
  explicitly checked files are included. Quit the app first. On Windows,
  Installed Apps also checks Windows Installer records for the current user.
  Products registered in multiple scopes stay read-only. Unique, verified
  MSI products offer **Uninstall…**. Review the product, then
  choose **Continue in Windows Installer** to open the interactive removal
  dialog. For eligible MSIX and AppX packages signed by the Store, an enterprise or a trusted developer with one Start
  menu entry, check the full package ID before choosing **Remove app**. This
  affects your account only and may delete local app data. Task Manager checks
  the registration again and verifies removal before reporting success. Development-mode registrations stay read-only.
  The list refreshes after successful removal. Packages with a resource ID
  appear in the list and stay read-only in Task Manager. For these and other
  Windows entries without a direct uninstall button,
  use **Copy name** and **Open Settings**. Search for the name in Installed apps,
  choose Uninstall if available, then return and choose **Refresh**. Replay
  stays read-only. Demo changes last for the session.
  On Debian-based Linux, **Remove package** affects all users. Review the
  package name and all listed launchers, including those hidden by search.
  Only unambiguously owned optional or extra packages are eligible. Essential,
  protected and held packages stay read-only. Task Manager checks dependencies,
  then requests system authorization via pkexec for dpkg to remove the single
  package. This requires a desktop authorization agent. The request does not
  purge configuration or automatically remove other packages.
  On RPM systems with pkexec and PackageKit 1.x (dnf, dnf5 or zypp), review
  the package and its launchers before choosing **Remove package**. This affects
  all users. Task Manager requires a single-package simulation, rechecks the
  installed version and launchers, then runs an RPM test transaction before
  requesting authorization for that exact label. If the simulation would remove
  another package, the review explains why removal stopped. Other RPM entries
  stay read-only.
  Flatpak rows show the installation scope and branch. If the same reference
  is installed for both your account and the system, the review shows which
  copy stays installed and its size when available. Check the full reference
  before choosing **Remove Flatpak**. Task Manager rechecks the installed commit and scope,
  asks Flatpak to keep app data and related extensions, then verifies removal.
  Copies in other scopes count separately and stay installed. Task Manager
  follows the user and system Flatpak directories when looking up icons
  and skips duplicate desktop launchers from those installations.
- **Connections** and **Drivers** show read-only
  snapshots. Search across columns, click a header to sort, select a row for details
  or use Refresh to request new data. The first ring shows the share of rows matching
  the filter. Other rings use the full inventory as their denominator. These
  inventories reflect local permissions.
- In **Connections**, Public selects sockets with a remote IP address outside
  common local and reserved ranges. It does not test reachability. Local IPC
  lists named Unix sockets on macOS and Linux. Processes counts distinct
  visible process IDs. The blue and orange lines show receive and send rates
  across all reporting interfaces, independent of the selected socket. Hover
  over System traffic for the current rates.
- **Drivers** also shows each selected driver's share of the reported wired
  memory. On macOS, expand **Linked modules** to see dependencies and
  select one to jump to its row. A dim entry is filtered out or could not be
  matched. Search finds linked bundle IDs as well as the driver's own ID,
  load index, UUID and image size. Copy details includes the full list
  of links, including in replay. The
  Extensions filter shows drivers with bundles in the standard extension
  folders. Reveal in Finder checks the bundle ID again before opening the
  folder. Apple and third-party labels use the bundle ID prefix and do not
  verify the publisher's signature. Dashes indicate unavailable readings.
- **Energy** in Performance ranks five live processes by estimated demand.
  Hover the power graph to inspect watts at a sample. On macOS and in the
  demo, choose **Wakeups/sec** to rank processes by interrupt wakeups per second.
  Choose **Idle/s** to see which processes wake the CPU package from idle.
  Choose **Interrupts** to return to interrupt wakeups. The bars compare
  each rate with the busiest visible process. Properties shows
  the same rate. Missing samples, reused process IDs and counter resets break
  the calculation. Neither counter contributes to the energy score.
  Select a row to inspect that process. Each score compares activity within
  the current sample. The busiest measured process scores 100. The score
  has no physical units and cannot tell you how many watts a process uses.
  The estimate starts with total CPU percentage and adds 0.6 times GPU
  percentage, 0.4 times disk throughput and 0.6 times network throughput.
  Both throughput terms use decimal MB/s in both directions combined.
  A CPU reading is required. Other inputs contribute only where available.
  Each platform can expose different counters, so avoid comparing scores
  across machines.
- **Thermals** in Performance tracks the hottest temperature at each sample.
  Select a sensor card to inspect its history. Each chart fits its own
  readings by default. Choose **Full range** to compare temperatures on a
  common 0–110 °C scale that expands for readings outside that range.
  The Thermal state card in Energy and Power & Freq opens this view when
  the machine reports temperature sensors.
  On supported Macs, CPU and GPU hotspots show the highest reading among
  the available sensors for each chip area. Select a fan for its speed
  history and minimum, average and maximum over the selected time span.
  A stopped fan reads 0 RPM. Missing readings leave gaps and do not affect
  the average. Fan monitoring is read-only. The browser demo simulates cooling.
- **Power & Freq** groups measured sensors by device and type. Expand a branch
  to see current readings, ranges and animated logical CPU utilization. Reset ranges
  starts a new measurement period. Desktop providers read the power source and
  battery charge when available. macOS and Windows also report energy saver
  status where supported. macOS reports thermal state and reads whole-system
  watts on Macs that expose the AppleSMC PSTR sensor. Click System power to
  open Energy. Average and peak use the individual readings in the selected
  history, skipping gaps even when the graph compresses older samples.
- **Flight Recorder** captures machine details and telemetry snapshots, including
  process rows. Hover over a strip to inspect a CPU or graphics engine.
  Hover over any chart to compare the same sample across all six panels.
  During replay, click a chart to pause at the indicated time on every page.
  A compressed column shows an average and selects its newest sample.
  The media panel shows the busiest reported video engine on the first GPU.
  With no media readings, that space shows power or incoming network traffic.
  Use Record and Stop in the footer, then play, pause or scrub from
  any page. The previous and next buttons in Flight Recorder pause playback
  and step by one sample. Select 0.25×, 0.5×, 1×, 2× or 4× to scale the
  recorded intervals, including gaps between readings. The speed applies
  across pages for the session. At short intervals, chart and meter transitions
  shorten to finish before the next sample. Late frames pick up where the
  playback clock is, and seeking shows the selected reading immediately.
  The last sample finishes its slide after playback stops. In narrow windows,
  the recording actions wrap below the timeline to keep the slider usable.
  Go live returns to the latest
  sample. Process actions are disabled during replay. Inventory reports and disk scans
  received during recording appear from their capture sample onward. Visit or refresh
  each inventory you want to capture. Benchmarks always measure the current device.
  Desktop users can save and open `.tmtrace` files. The browser keeps recordings
  in memory. Save before replacing a recording, opening another or closing the app.
  Recordings stop at 3,600 snapshots or one million cumulative process rows,
  whichever comes first. **Keep trace files private** because they can include
  account names, executable paths, host names, IP addresses and scanned file names.
- **Disk Space** shows mounted volumes. Press Start to scan the selected volume
  or Folder to choose a directory. Scan Downloads stops at 100,000 entries.
  The parallel scanner includes hidden files and skips symbolic links. Totals
  reflect logical file sizes, so hard links can be counted more than once.
  Switch between Balls and Treemap to explore the largest 100 files, select a
  shape to see its path, or expand Largest files for a sortable list. The map
  excludes empty files. Group by type or top-level folder for totals across
  the entire scan. Folder colors show the largest file category by bytes.
  Click a type or folder in the sidebar, or select a group on the map and
  choose Show files, to see its matches among the 100 largest files. Sidebar
  bars always show the share of total scanned bytes. A folder can have a
  nonzero total even when none of its files made the top 100. Click All files
  to remove that filter. You can explore recorded scans the same way.
  History shows the last ten scans with UTC completion times. Select one to revisit it.
  Stop or leave the page to cancel a scan. Demo scans use simulated files.
- **Benchmarks** measures the device running the app, even in demo mode. Choose
  a 64-bit integer mix, a double-precision logistic map or a 1 MiB memory copy.
  Desktop CPU tests run a single thread followed by up to 64 parallel workers. The browser runs
  short single-thread batches and reports average and peak throughput. Run score
  calculates a TaskManager Score from the three sustained single-thread rates.
  Divide each CPU rate by 100 million iterations/s and copy speed by 10 GB/s.
  The score is 1,000 times the geometric mean of those ratios. These reference
  rates set the scale. Compare runs in the same build and environment.
  Theme and language changes keep the current test running. Switching tests
  fades in the dials while the controls and exact readings stay visible.
  Leaving the page cancels the current test. A partial suite preserves the previous
  score. Session history holds the last 20 completed tests. Select a result to
  review both gauges. Back restores the previous view. The percentage compares
  the first reading with the previous result for the same test, source and
  worker count. For downloads the source is the host alone. Reset stops the
  selected test and clears the gauges. Clear history removes previous results
  and the score.
- **Internet** on desktop measures one HTTP or HTTPS download. Paste a direct
  file URL and press Start. Use a public test file you have permission to download.
  The test discards the data and stops at EOF, 32 MiB or the first read after
  15 seconds. A 20-second timeout bounds the request. It rejects redirects,
  credentials in URLs, web pages and HTTP compression. Stop or leave Benchmarks
  to cancel. A blocking read can take up to five seconds to return.
  Average Mbps includes connection time. Peak is the fastest of the full run
  and windows of at least 200 ms. Short downloads can show identical rates.
  Only the host and rates appear in session history. The address field lasts
  until you leave the page. Run score never makes a download request.
- **GPU** measures a 32-bit integer workload on a desktop compute adapter.
  It prefers a discrete GPU, accepts integrated GPUs and rejects software,
  virtual and unidentified adapters. Each pass checks the first and last GPU
  results against the same calculation on the CPU. Average and peak rates
  include command submission, execution and readback. The unit is billions
  of loop iterations per second. GPU results stay separate from Run score.
- **Disk sequential** and **Disk random** are separate desktop tests. Select one
  and press Start to write and read a private 32 MiB file in the system temporary
  directory. The sequential test uses 1 MiB blocks. The random test visits each
  4 KiB block once per pass. Both sync writes after each MiB and report decimal
  MB/s. Reads may come from the OS cache, and the temporary directory may use
  memory-backed storage. These are filesystem rates. The temporary file closes
  automatically on completion, cancellation or error. Neither test runs during
  Run score.
- **Settings** saves preferences in a per-user JSON file on desktop and local storage
  in the browser. Use the section bar to jump to a group in the page or
  floating window. The panel fits a smaller window and restores its position when space returns. Hover over a section icon for its name.
  The selected card lights up as you navigate. Changing the theme or language
  keeps your place. If you use the floating window during an inventory refresh
  or disk scan, the work continues and the last results stay visible. A language
  change updates scan progress and searches the translated labels again.
  Scrolling manually interrupts a jump. In Graphs, switch the
  live preview between CPU activity, GPU activity and memory, NPU active time,
  RAM, disk activity, network traffic, Energy and Thermals. Under Disk,
  switch from throughput to timing, latency and queue depth, or average request size.
  Network also offers average packet size for adapters with packet counts.
  Hover over either chart to compare both directions at the same instant.
  Idle intervals leave a gap when no requests or packets were counted.
  Under Memory,
  choose Compressor to compare the original size of pages with the RAM
  they occupy after compression. Choose Commit charge to compare committed
  virtual memory with the current commit limit. Each option appears when
  both readings are available. Choose Page backing to compare anonymous and
  file-backed RAM or Page lists to compare active and inactive RAM.
  On macOS and in the demo, choose Memory cache for cached and purgeable
  bytes or Free pages for unused RAM and speculative reads.
  Choose Tagged pages on supported Macs to see the same comparison as in Performance.
  You can also inspect swap, compression, page I/O,
  faults and page reuse when measured. These charts count events per sample.
  Hover over the graph to inspect an earlier interval. Energy offers
  measured system power and individual watt sensors. Thermals starts at
  the hottest temperature when available. Choose a sensor to follow its
  temperature or fan speed across samples. The picker remembers each
  selection while you switch graphs. Under CPU, choose Overall, a core class,
  a NUMA node or a logical processor where available. This leaves your
  Performance view unchanged. Each view includes kernel activity. Overall
  also shows package temperature when available. Choose Load average
  to compare all three periods on a shared scale, including during replay.
  Changing the unit in Appearance updates the scale, legend
  and hover readings. Disk and Network start with the devices shown in Summary.
  Under GPU, choose an adapter to compare utilization and memory. Choose
  an engine to compare its activity with the adapter at the same instant.
  The picker lists only engines with measured history, using the GPU numbers
  from Performance when there are multiple adapters.
  When multiple drives, adapters or accelerators are available, choose one
  beside the Graphs heading. Narrow windows use icons with tooltips. Hover
  over a reading for the device name. Preview choices stay
  local to the page or floating panel and leave Performance unchanged.
  Hover over a graph to see the value and time of a reading. Live charts show
  elapsed time before the newest reading. Replay shows time from the start
  of the recording. Compressed columns show an average and the time range
  it covers. The horizontal axis follows sample age. Changing the sampling
  interval can change how much time separates adjacent points.
  Live graphs keep moving under the pointer. Compressed and replay charts settle for inspection.
  The same readout is available on Summary’s CPU and memory charts and the
  CPU, GPU, NPU, memory, disk, network, energy, temperature and fan graphs in Performance.
  Choose the theme, temperature unit, display font (Noto Sans or
  Cascadia Code) and animation rate (off, 30, 60 or 120 fps). With no readable profile,
  Task Manager starts with motion off if the desktop or browser requests reduced
  motion. Otherwise it starts at 60 fps. A saved rate takes precedence.
  Settings → Graphs → Pixels per update defaults to Recent detail. Readings spread out
  on the right and gradually move closer together as they age. Even spacing fits the
  same readings uniformly. Fixed spacing keeps each update 2, 4, 8, 12 or 16 logical
  pixels apart and clips older points when space runs out. Compression uses even columns. On larger Summary
  plots, compression labels show the maximum samples per column. Older
  columns stay in place while a group fills. The memory scale follows peaks
  as they enter and leave the chart.
  Process CPU can be shown relative to one logical core, so
  multithreaded tasks may exceed 100%. Desktop users can also hide TaskManager from
  process lists and keep its window on top. The floating panel fades in and out
  at the selected rate. Turning motion off opens and closes it immediately.
- **Sampling interval** in Settings → Graphs controls how often the live
  machine takes a reading. Choose 500 ms or one to five seconds. Changing
  the interval keeps existing samples and affects new recordings immediately.
  Playback follows the original timestamps. The animation frame rate is independent.
  The status dot pulses when a reading arrives, unless motion is off. Hover
  over it for the selected interval.
- **Language** in Appearance switches the interface between English and Spanish.
  Names and paths keep their original spelling. Some tooltips and platform
  messages remain in English. Inventory search accepts translated and original states.
- **Updates** in desktop Settings checks GitHub for a newer stable release.
  Choose Check now or enable Check at startup (off by default). Results fade in
  at your animation rate or appear immediately with motion off. Dismissing the title
  bar notice keeps View release in Settings. It opens GitHub for a manual download.
  Demo and screenshot modes skip update checks.
- **Desktop** in Settings shows live CPU, GPU and memory percentages. Pick
  any combination independently for the app icon and menu bar or system tray.
  Green tracks CPU, blue tracks the busiest GPU reporting a valid utilization
  percentage, and magenta tracks memory. These meters follow current sampling
  even during replay. Partial segments brighten with load. The Settings previews
  ease between samples at your chosen frame rate. The tray menu and tooltips
  follow the app language. A dash means no reading. Use the tray menu to restore the
  window, open Summary or Settings, or quit. Hide on close keeps sampling and
  recording in the background. Without a usable tray, closing minimizes the
  window. Use Quit in Settings to exit in either case.
- **Control + Shift + Escape** can bring a running instance forward. All desktop
  integrations default to off. Settings shows whether the shortcut is active. Hover
  over a failure for details or use **Retry**. Linux uses X11 for the shortcut and window icon and
  StatusNotifierItem for the tray. On Wayland the window minimizes on close
  when hiding is enabled. Restore it using the desktop's window switcher.

Run `cargo run -p taskmanager-native` for live data.
Run `cargo run -p taskmanager-native -- --demo` for a simulated machine or
`cargo run -p taskmanager-native -- --dump-snapshot 2` for a headless check of your machine.
To preview a minute of simulated readings in both themes, run
`cargo run -p taskmanager-core --example summary` and open `target/summary/`.
For full-resolution page and device previews in both themes, run
`cargo run -p taskmanager-core --example screenshot_pages -- target/pages`.
For Spanish previews use `cargo run -p taskmanager-core --example screenshot_pages -- target/es --spanish`.
Run `cargo run -p taskmanager-core --example motion` to measure Flight Recorder layout
and software paint time at a virtual 60 Hz. Add `-- --frames` to save the animated
frames under `target/motion/`. Use `-- --correlate` for linked chart inspection,
`-- --cores` to compare processors, `-- --queue` for CPU demand, `-- --pressure` for linked stall history, `-- --paging` for Memory activity, `-- --iops` for linked drive charts, `-- --gpu` for GPU history, `-- --processor` for the Processor dashboard,
`-- --disk` to measure transitions between the
disk map views or `-- --compressed` for Summary with compressed history. Add `--animation` after `--` to export a looping PNG under
`target/motion/`. These timings exclude display presentation.
Use `--device-scroll --animation` to follow the selection from CPU to Fan 1 and back.
Use `--packets --animation` to inspect traffic and packet rates together.
Use `--packet-size --animation` or `--request-size --animation` to switch the
second chart between rates and sizes while inspecting a sample.
Use `--drops --animation` to see packet rates alongside error and drop counts.
Use `--sidebar --animation` to watch the sidebar open and close on Settings.
Use `--nav-settings --animation` to switch between Flight Recorder and Settings.
Use `--pages --animation` for a 16-second tour. It clicks every sidebar row
and the Settings button, saves `target/motion/pages.png` and reports the
first frame and 95th percentile layout and paint times for each page.
Use `--sessions --animation` to watch login records change on Users.
Use `--service-selection --animation` or `--startup-selection --animation`
to follow a selection between rows and watch the details update.
Use `cargo run -p taskmanager-core --example motion -- --backing --animation`
to watch the shared cursor across memory graphs in `target/motion/backing.png`.
Use `cargo run -p taskmanager-core --example motion -- --preview --animation`
to watch the 31-second Settings preview loop in `target/motion/preview.png`. The animation
stores changed rectangles and preserves every frame's duration. Run
`cargo test -p taskmanager-core --example motion` to check decoded pixels and timing.
Use `--benchmarks --animation` to run the three portable benchmarks and watch
the dials switch between results. The numbers show the measured values while
the pointers move. Turning motion off makes the pointers snap into place.
For a desktop run, use
`cargo run -p taskmanager-native --example cpu_benchmark -- --compact --animation`.
It runs the integer and floating-point tests, saves both layouts at 1100 × 700
and 800 × 600, and records the floating-point run in `target/cpu-benchmark.png`.

Run `cargo run -p taskmanager-native --example gpu_pages` to render all 16
pages in both themes with the native GPU backend, even when the window is
covered. Append `-- --2x` for 2200 × 1400 output. The example clicks the real
navigation controls, checks page changes and verifies that the Settings
highlight moves and returns to its original pixels on reversal.
Look in `target/gpu-pages` for the PNGs. Timing covers 30 frames per page
and 30 frames for the reversal in each theme, using a virtual 60 Hz clock.
It includes layout, submission and waiting for the previous GPU frame.
Pixel readback, PNG encoding and desktop presentation are outside the timing.

For a closer look at navigation, run
`cargo run -p taskmanager-native --example gpu_pages -- --switches --2x`.
It cycles through Summary, Performance and Settings 40 times. Each measurement
starts after the click and covers the first frame, including any sample due
that frame. The report separates sampling, layout, painting and submission
with GPU pacing. The first, mean and 95th-percentile times include all four.

Run `cargo run -p taskmanager-native --example window_settings` in a desktop
session to exercise the theme picker and Always on Top. It renders Settings
in software, uses a hidden native window and leaves saved preferences alone.
It checks the native window level on macOS and Windows, the title bar theme
on macOS and the control state on Linux. On macOS it reads back all
seven Dock meters from AppKit, checks their channel order and localized
accessibility descriptions, and compares the original artwork and description
after switching Off. It briefly adds a menu bar meter and checks that Settings
switches to minimize when the item disappears or its button is disabled,
then offers hide again when the button returns. Set `TASKMANAGER_SETTINGS_PREVIEW` to a directory to save
the Settings screens and the meter images. Windows CI also reads back the
title bar and taskbar icons as Settings switches from CPU to all meters
and back to the original artwork.

On macOS or Windows, append `-- --visible` to the example command to run
a short demo in a real window. It opens Settings with the keyboard shortcut,
sets live meters and toggles Always on Top. It closes through the OS, checks
for a new sample taken on a worker after the window hid, then turns off the tray or menu bar
item and checks that the window returns. It restores the original app icon
and uses Quit in Settings. Input goes directly to the demo, which leaves
saved preferences alone. Windows CI adds `--warp` for software rendering.

On Linux the tray keeps the newest reading while the desktop is busy. To test
delayed registration, icon updates, menu commands and loss of the tray service,
run the test watcher on its own session bus so it cannot affect your desktop.

```sh
dbus-run-session -- env TASKMANAGER_CHECK_MOTION_PORTAL=1 cargo test -p taskmanager-native linux_private_motion_portal
dbus-run-session -- env TASKMANAGER_CHECK_TRAY=1 cargo test -p taskmanager-native linux_tray_registration_updates_actions_and_watcher_loss
```

## Build from source

You need a Rust toolchain (1.95 or newer). The workspace expects
[agg-gui](https://github.com/larsbrubaker/agg-gui) and its own path dependencies,
[agg-rust](https://github.com/larsbrubaker/agg-rust) and
[tess2-rust](https://github.com/larsbrubaker/tess2-rust), checked out next to this
repository (`../agg-gui`, `../agg-rust`, `../tess2-rust`), as they are in the `rust-apps`
superproject:

```sh
git clone https://github.com/larsbrubaker/TaskManager.git
git clone https://github.com/larsbrubaker/agg-gui.git
git clone https://github.com/larsbrubaker/agg-rust.git
git clone https://github.com/larsbrubaker/tess2-rust.git
cd TaskManager
cargo run --release
```

Or use the launchers, which build a release binary and start it: double-click
`run-mac.command` on macOS or `run-windows.cmd` on Windows, or run `./run-linux.sh` on
Linux.

Run the Rust checks with `scripts/pre-commit-check.sh` or `.ps1` on Windows.

On Ubuntu, the package tests use disposable local fixtures. Run them as a
regular user with dpkg, rpm, rpmbuild, flatpak and dbus-run-session available.
The dpkg and RPM tests check dependency refusal in private databases. The
Flatpak test updates one of two installations, rejects the previous review
and removes only the updated user copy. Its private bus isolates it from the
system helper. In a disposable Ubuntu VM, add `TASKMANAGER_CHECK_SYSTEM_FLATPAK=denied`
to verify both copies survive an unauthorized system removal. For the same
fixture running as the guest administrator, use `removed` to verify that
only the personal copy remains. A private D-Bus service simulates
PackageKit responses. These checks skip desktop authorization.

```sh
TASKMANAGER_CHECK_DPKG=1 cargo test -p taskmanager-native dpkg_dependency_check
TASKMANAGER_CHECK_RPM=1 cargo test -p taskmanager-native rpm_private_database
TASKMANAGER_CHECK_FLATPAK=1 cargo test -p taskmanager-native flatpak_distinguishes_private
dbus-run-session -- sh -c 'DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" TASKMANAGER_CHECK_KIT=1 cargo test -p taskmanager-native packagekit_private_bus'
```

On Linux with Docker and Python 3, run `scripts/check-packagekit.sh` for a
real DNF simulation. Building the Fedora image needs network access. The test
runs offline on a private bus with two fixture packages, stops before
authorization and verifies that both are still installed. You can pass the
path to a prebuilt Linux native test executable as the first argument.
Set `TASKMANAGER_DEPENDENCY_PREVIEW` to a PNG path when running the
`rpm_review` UI test to see the compact warning.

## Browser demo

With the sibling repositories above, install Bun and wasm-pack. From the
TaskManager root, build and serve the same static bundle used by GitHub Pages.

```sh
rustup target add wasm32-unknown-unknown
cd demo
bun install --frozen-lockfile
bun run wasm
bun run build
bun run preview
```

Open the local address printed by Vite in a browser with WebGPU or WebGL 2.
The app runs in the browser. Process and system readings come from the simulated
machine. Benchmarks measure the device running the browser. Settings persist in
local storage when available. On first launch, a browser that requests reduced
motion starts with animations off. Choose an animation rate in Settings to
override that default on subsequent visits.

For the browser test, install Node.js 22 or newer. From `demo/`, run
`bunx playwright install chromium` and `bun run test` after the build.
The test serves `dist/` under `/TaskManager/`, visits all 16 destinations,
checks that sampling continues and follows row selections through refreshes
on Startup apps and Services. It checks CPU queue and I/O counts, load averages, disk timing and GPU engine previews,
verifies two settings after a reload and tests WebGL 2 at double resolution
with storage blocked.
In Settings → Appearance, **Animation rate** defaults to **Match System** for
new profiles. It follows reduced motion while the app is open. Choosing Off
or a fixed rate overrides it until you select Match System again. Older profiles
keep their saved rate. The browser test checks live changes, a saved 30 fps
override across reload and returning to Match System. Chromium screenshots go to
`target/web-*.png` in the repository root. For the same checks on another
engine, install it with `bunx playwright install webkit firefox` and run
`BROWSER_ENGINE=webkit bun run test` or `BROWSER_ENGINE=firefox bun run test`.
Those runs write to `target/webkit/` and `target/firefox/` respectively.
Set `BROWSER_HEADED=1` to run with a visible window. Linux CI uses
`LIBGL_ALWAYS_SOFTWARE=1 BROWSER_ENGINE=firefox BROWSER_HEADED=1 xvfb-run -a -s "-screen 0 1600x1000x24" node smoke.mjs`
to give Firefox a virtual display for WebGL 2.

Run CI manually on `main` with **Publish the verified demo** selected to publish
after the desktop and browser checks pass. Normal pushes only run checks.
From `demo/`, run `node smoke.mjs --published` to repeat the browser checks
against [the public demo](https://larsbrubaker.github.io/TaskManager/).

## License

TaskManager uses the [MIT license](LICENSE). The bundled Cascadia Code font
uses the [SIL Open Font License](taskmanager-core/assets/CascadiaCode-LICENSE-OFL.txt).
