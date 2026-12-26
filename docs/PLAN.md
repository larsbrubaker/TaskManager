# TaskManager — Plan

A native task manager and system monitor for macOS, Windows and Linux, built on agg-gui,
shipped native plus a WebAssembly demo on a simulated machine. It is a **clean-room
implementation of the design of TMOG** (Task Manager OG, tmog.org, by Dave Plummer): we
reproduce its screens closely by looking at them, and nothing else. We never read,
decompile or reuse TMOG code, and we ship under our own name, logo and copy.

**Status · 2026-12-17** — All 14 sidebar destinations and Settings are in 0.2.10. See the [handoff and open work](HANDOFF.md).
Native sampling runs on a worker with bounded delivery. The browser and native demo
step a seeded sampler on the UI clock. Live traces scroll linearly between readings. When delivery runs late by up to one sixth of an interval, the next slide recovers that time gradually so an on-time reading can follow without a jump. Longer stalls restart at normal speed. This adjustment leaves recorded times, replay and meter easing unchanged.
Dashboard meters ease over 360 ms. Live and replay charts keep moving during inspection. Compressed charts track sliding samples up to the first fixed bucket. A stationary pointer follows the nearest visible sample as the chart scrolls. Linked plots and CPU labels use the source chart’s spacing and sample clock. The default Recent detail time axis gradually expands the most recent intervals on the right. Even spacing and fixed pixel pitches are available in Graphs.
Performance opens on Logical CPUs when available. Profiles remember the page, device and CPU view. Taller windows give the CPU plots more space. Fixed-scale grids with at least eight cores reuse the moving trace between endpoints. On the 2× offscreen GPU benchmark, mean Performance frame times fell from 10–19 ms to 5–6 ms across two runs in each theme. Missing samples break traces
and their shading. In compressed mode, incoming samples merge into the first
partial bucket and older buckets stay still. The Summary CPU plot labels
percentages and, when available, temperatures on separate axes. Its footer
includes measured frequency and package power where available. Memory limits
move with the fitted graph when a peak enters or leaves history.
Segmented meters fade the leading cell, halo and highlight together so even
a change smaller than one segment is visible.
The sidebar opens and closes in 240 ms, reversing from its current width. The highlight takes 210 ms and follows rapid changes from its last painted
position. Inventory selection, filters, switches, app checkmarks and ranking fades also reverse from the last frame when input arrives between draws. Resizing keeps the slide on its original clock as rows compress around the fixed More divider. Page content fades in over 210 ms, sharing the original deadline across rapid clicks. Settings crossfades the selection between the sidebar and footer. The slide, inline Settings crossfade and page reveal all start at the navigation event, survive theme and language changes and catch up after a delayed paint. Input inside a page immediately clears its reveal. Floating Settings preserves the current page highlight. Its footer fade follows the time of the open or dismiss command. The Spanish footer gives extra room to Modo oscuro and keeps its divider fixed across theme switches. Inspect with `--nav-settings --animation` or click through all 16 pages with `--pages --animation`. Turning motion off makes transitions immediate and cancels pending navigation frames. Short windows hide the logo and tighten row spacing to keep Settings and the theme switch visible.

Performance remembers the CPU view when switching devices. Providers reporting
multiple core classes enable a chart per class alongside the overall and logical
CPU views. Each chart averages its members at each sample, leaving gaps for
incomplete readings and keeping compressed history aligned. The NUMA option
appears for complete mappings with multiple nodes. Charts use the OS node IDs.
Hover over a heading to see its logical processor indices. Graph readouts stay on the roomier side of the pointer while the marker follows the closest sample. Linked plots map the pointer by time scale and reserve space for the widest interval. Per-core, class and NUMA plots share a cursor and update their captions together (`--cores --animation`). The CPU mode survives
theme changes and playback when the topology supports it. Older recordings
open without a NUMA mapping. Device labels and backgrounds change together as the marker crosses them. Thumbnails stay live. Performance, System Info and Benchmarks start the row marker and detail fade at selection time. Rapid switches share the running fade. After a delayed first frame the marker, automatic scroll and details catch up together. Long device jumps ease in and out while the
detail pane fades in. Automatic scrolling follows the marker, clears the edge fades and yields to wheel input.
Disk, network and power plots ease between scales as peaks change. Disks with
active-time data get a separate percentage plot. Network details link
to Connections. Transfer charts round their scales up in
quarter steps within each power of two, with 5% headroom and synchronized rate ticks.

Summary shows the higher of receive and send utilization when the interface
reports both link speeds. Performance shows separate animated meters with
rates in bytes per second and capacity in decimal bits per second. Missing
capacity keeps the adaptive throughput view. Linux uses sysfs. Windows
uses GetIfEntry2 for active Ethernet and Wi-Fi adapters at inventory refresh.
macOS reads the single 64-bit interface line rate from the kernel MIB
for active Wi-Fi and Ethernet hardware ports. Live samples enumerate names and indices together and check the name on each MIB result. Inventory refresh remains the fallback if enumeration fails. In two 12-sample release comparisons on M5, the network phase averaged 0.10 ms after warm-up, down from 1.04–2.02 ms. This measures just the network phase.
Older traces with one speed
use it for both directions. A partial transfer sample shows the measured
direction by name in Performance and leaves a gap for the missing value. Packet rates share the byte graph’s cursor. Performance also shows cumulative packet and interface error totals (Darwin interface MIB, Linux /proc/net/dev with sysfs fallback, Windows interface counters). Linux queries addresses only during inventory via nix getifaddrs. Performance and Settings → Graphs → Network compare receive and send rates for interface errors and local drops on a shared scale. These counters describe local events. Rates use adjacent raw counters and elapsed capture time, including after a replay seek. Resets, missing readings and equal timestamps leave gaps. In Performance the second plot switches between packets, average size, errors and drops while the traffic chart stays in place. The live MTU test checks these directional rates against two samples. On macOS all 88 readings across 22 interfaces matched.
Run `cargo run -p taskmanager-core --example motion -- --network --animation`
for a burst, `--packets` for paired graphs or `--traffic` for dashed traces and compression bands. Run
`TASKMANAGER_CHECK_LINK=1 cargo test -p taskmanager-native live_link_speeds_match_sampled_interfaces -- --nocapture`
on a connected host to check the live counters. On macOS, packet totals matched loopback exactly and fell between two successive `netstat -ibn` snapshots during active traffic.

Thermals tracks the hottest reading and preserves gaps in live and recorded data.
Supported Macs expose AppleSMC CPU and GPU peaks and fan speeds. Fan cards
open RPM charts with uncompressed window statistics. Preview the sliding list
with `--cooling --animation`. On a fan-equipped Mac, check the live readings with
`TASKMANAGER_CHECK_COOLING=1 cargo test -p taskmanager-native cooling_reaches_thermals`.

On Macs with AppleSMC PSTR, Energy plots measured system power with a
moving watt scale. Average and peak use uncompressed readings in the selected
history. Power & Freq links to Energy. Energy, hotspot, temperature and fan histories grow with the window and follow the active theme. Set TASKMANAGER_SENSOR_LAYOUT to an existing directory when running the sensor_layout test to capture both themes at three window heights. Without watts, power source, charge,
energy saver, thermal state and process rankings remain available when supported. macOS reports interrupt and CPU package idle wakeups/sec in Energy and Properties (`--wakeups --animation`). The native process test compares ri_pkg_idle_wkups against independent V2 readings and follows the top row into Properties. Power cards wrap into pairs when the localized readings need more space.
The five busiest visible processes link to Processes. Bars track PID and start
time. Demo, native, Properties and replay share the unitless score in the README.
Run `TASKMANAGER_CHECK_WATTS=1 cargo test -p taskmanager-native power_page_matches_native_sample`
on a supported Mac to compare the displays and history with live samples.

**Current scope** — Inventories use snapshots with background native
queries, search, sorting and details. The macOS providers use launch definitions,
launchd jobs, standard application folders, visible Internet sockets and loaded kernel
extensions. Linux and Windows providers still need on-device verification. The Users page
groups processes by owner with animated CPU and memory fills. A separate snapshot of
visible logins comes from who on macOS and Linux and WTS on Windows. Refresh is
manual. The recording stores the visible records without remote hostnames.
The macOS query has run locally and the Windows reader has been cross-compiled.
Power & Freq groups sensors with session ranges and animated utilization bars.
Gaps preserve ranges. Source and charge use IOKit, GetSystemPowerStatus or Linux
power supply uevents. macOS adds NSProcessInfo thermal state and has live coverage.
Flight Recorder captures up to 3,600 samples or
one million process rows. Six linked charts adapt to available counters. Hover to compare or click to seek to the sample shown on the last painted replay frame.
Sample steps pause playback. Rates from 0.25× to 4× apply across pages. Desktop reads and writes
versioned, checksummed zstd chunks in `.tmtrace` files. Browser replay is in memory.
Performance uses whole drives via macOS IOKit, Linux sysfs and Windows PDH. Disk and network plots share spare window height. Average request sizes use matching byte and completion rates. Record mean read and write latency separately from the aggregate using IOKit total times, Linux read/write ticks and PDH seconds per read or write. Each idle direction has a gap. Completed read and write counts come from the same device counters as IOPS, including the first sample. They survive replay alongside optional macOS error and retry totals. Linux sysfs in_flight and Windows Current Disk Queue Length supply instantaneous outstanding requests, including zero on idle drives. Older recordings leave gaps. Windows CI compares raw PDH counts with rate activity. Linux CI checks both totals against /proc/diskstats. Older traces omit the cards.
Active time requires a busy or idle counter. Both meters share that percentage. Hover links disk throughput, IOPS, activity, latency, average queue depth and in-flight requests by sample index (`--iops --animation`). Settings groups all three timing plots under Disk timing when available. Read / write latency compares the two directions on a shared scale with a linked cursor. TASKMANAGER_LATENCY_PREVIEW sets the filename prefix for compact English and Spanish graph_inspection previews. Set TASKMANAGER_DISK_SPANISH to a PNG path for the compact_spanish_disk_preview test.
Set `TASKMANAGER_CHECK_DISK=1` and optionally `TASKMANAGER_DISK_PREVIEW` to a PNG path. Use `TASKMANAGER_STORAGE_STATS` for the tall layout.
Run `cargo test -p taskmanager-native storage_reaches_performance` on macOS or Windows (Windows cross-compiled only), or `linux_disk_reaches_performance` on Linux (verified on ARM VirtIO).
Benchmarks measures single-thread and parallel CPU throughput on desktop, single-thread
average and peak in the browser, and memory copy speed on both. Summary adjusts the
process count to the window height. Settings supports a page or floating panel,
persisted preferences, live graph previews matching the active Performance theme, temperature units, Noto Sans or Cascadia
Code readouts, fitted or fixed graph spacing (2–16 logical pixels), 30/60/120 fps or
reduced motion, process display options, desktop always-on-top and About. New or unreadable profiles use Match System for motion. The desktop checks accessibility during idle passes on macOS and Windows, Linux subscribes to Settings portal changes and the web shell listens for prefers-reduced-motion. The hint shows the effective rate. Changing other settings preserves this choice. Explicit rates and older saved profiles stay fixed until Match System is selected. Graphs, meters and navigation schedule the next frame so the shell can sleep between ticks. The Settings bar measures translated titles and fits all seven desktop section names at 800 × 600 in English and Spanish. Both edges of the selection follow the card fade through reversals. Settings keeps the section slide on its original schedule when a resize clips the scroll position.
Desktop options include independent CPU, GPU and memory combinations for both icons (highest measured GPU utilization),
a tray menu, Control-Shift-Escape registration and hide on close. These are
opt-in. The Window section shows the current close action in English or Spanish. With Hide on close enabled, losing the tray switches the action from hide to minimize. A Quit
button remains available in Settings. Meter previews ease for 360 ms on the live summary bars’ sample clock, catching up after a late paint. Both icon hints fit at 800 × 600 in English and Spanish with full details on hover. Native icons update once per change and tray menus follow the app language. The macOS smoke check exercises native
icon updates, shortcut registration and window hiding/restoration. macOS verifies that the status item is visible and its button is attached, enabled and visible before hiding. Windows checks for a nonempty notification icon rectangle before hiding and retries the latest failed meter update when Explorer restores the icon. Windows CI exercises the native tray with `TASKMANAGER_CHECK_WINDOWS_TRAY=1` and checks minimize, hide, restore and Quit on its own window with `TASKMANAGER_CHECK_WINDOW=windows`, sending commands by localized menu title. The visible `window_settings` example on macOS and Windows also checks native close, continued meter updates while hidden, recovery after disabling the tray and Quit from Settings. Linux
uses StatusNotifierItem and limits the global shortcut and app icon to X11.
An Ubuntu ARM VM verified delayed tray registration, latest readings, menu actions and watcher loss on a private D-Bus session.
On Linux the window handle determines whether a registered tray can restore the app. Run `dbus-run-session -- xvfb-run -a bash scripts/check-linux-windows.sh` to check all seven X11 icon modes, tray activation, watcher loss and Wayland minimize fallback with both display sockets available. Physical Linux and Windows desktops still need on-device checks.
Desktop Settings checks the latest public GitHub release on demand and optionally
at launch (off by default). The check runs on a worker and survives page changes.
Only newer stable versions get a dismissible notice. The user opens the release
in their browser. The opt-in `cargo run -p taskmanager-native --example check_release`
checks the live feed without opening a browser or writing preferences.
Benchmarks runs integer and floating-point CPU workloads and a 1 MiB copy.
Run score combines the three sustained single-thread rates as documented in the README.
Progress spans all three tests. A cancelled run leaves the last complete score intact. Switching tests reveals just the dials over 210 ms. Changing theme or language keeps the same worker, measurements and history view. Leaving the page or closing the window cancels the worker and discards the address.
The test list shows the latest primary reading for each workload. Select a history
row to review its readings without starting a job. Back restores the original view. Desktop also measures
sequential and randomized buffered disk I/O on demand, with distinct write and
read gauges. A worker writes a 32 MiB temporary file, syncs every MiB, then
reads it back. Cache effects are included. All benchmark progress bars follow
the latest batch with the same timing as the needles. Run
`cargo run -p taskmanager-native --example disk_benchmark -- --animation`
to exercise both disk tests and save the random pass as an animated PNG at
`target/disk-benchmark.png`.
The desktop GPU test runs a WGSL integer kernel on a hardware compute adapter.
After warm-up and calibration it verifies the first and last lanes of each of
64 batches. A hardware check on Apple M5 with Metal passed. Windows and Linux
still need hardware checks. Run
`cargo run -p taskmanager-native --example gpu_benchmark -- --animation`
to run the same test through the page and save `target/gpu-benchmark.png`.
Internet measures a single user-initiated, bounded desktop HTTP(S) download
with live Mbps gauges. The URL stays in the page. Session history shows only
the host and rates. Run
`cargo run -p taskmanager-native --example download_benchmark -- --animation`
to test the real page against a paced local HTTP server. The animation in
`target/download-benchmark.png` shows loopback traffic.
Use screenshot_pages for both themes and compare_refs for local reference comparisons.

Desktop uses Cmd on macOS and Ctrl elsewhere with comma for Settings, B for the sidebar and F to select the active filter. Section jumps report their own frame deadlines even when the graph preview is idle. Settings accepts Page Up/Down and Home/End for section jumps. Queued jumps survive theme and language changes before layout. The section scroll, Settings preview marker and Performance CPU, disk and network tabs use input time so a delayed frame catches up with the chart. Escape dismisses menus before returning to the previous page. Search, sort, grouping, process scroll and the inspected scan survive Settings and appearance changes within a page visit. Switching pages or crossing between live and recorded data resets these choices. Settings has a fixed section bar with localized titles and a compact icon
layout. Changing the frame rate during a section jump, preview fade, icon transition, sidebar slide, page reveal or inventory drawer animation preserves its progress and finish time. Section jumps yield to manual
scrolling. The bar, cards and viewport share one eased transition (210–380 ms).
Reversals start at the last painted position and shorten to as little as 100 ms. Cards at the same scroll limit crossfade in place. The page and
floating panel keep independent positions during a session. Both sync preference changes in place. Switches and press rings follow the chosen frame rate, snap with motion off and reverse from the last painted frame and open menus defer external selections until they close. Changing theme
or language preserves an in-progress jump. Resizing or clicking the destination again keeps the original timing. A moved bottom limit redirects the remaining scroll from the last painted frame. The settings navigation tests check both window heights at 30/60/120 fps and compare viewport pixels during a floating window drag. The chosen section stays
visible until the user scrolls manually. At 800 × 600, the Graphs preview and all seven controls fit together with inline switch descriptions. Graphs previews CPU, GPU activity and allocations, NPU active residency with linked power when a single NPU has a measured ANE power history, memory, drives, network adapters, power, temperature and fan speed. Average request and packet sizes use matched rates for each sample before compression. Both directions share a byte scale and cursor. A newly available metric waits for the open menu to close. Narrow previews use icon tabs and place extended history captions below the plot. The Memory picker adds Compressor, Tagged pages, Page backing, Page lists, Memory cache, Free pages and Commit charge independently when both readings in each pair have been measured. It shares Performance’s byte scale and preserves gaps. Swap, compression, page I/O, faults and page reuse use Performance’s activity graphs and integer counts per sample. A new choice only rebuilds its own picker. Disk and Network pair throughput with IOPS or packets per second when recorded. Both plots track one cursor. Disk can switch to linked active time and response time, showing only measured histories and returning to the same drive’s throughput on rewind. Narrow previews show the event rates on hover. The GPU preview links adapter activity with allocation plots or a measured renderer, tiler or engine queue. Engine selections follow the hardware ID across reordering and keep gaps in the history. Overall CPU shares Summary’s temperature scale, units and sensor history. The picker also offers core classes, NUMA nodes and logical CPUs with their own usage and kernel histories. Missing group members leave gaps, as in Performance. CPU also offers Load average and the recorded scheduler counter (CPU queue or Runnable). When available, I/O blocked shares the scheduler axis and cursor. Its count stays separate from CPU demand and the percentage of time stalled.
CPU view and preview buttons share a reversible selection tint and underline. Both follow the same 210 ms transition between the visible and target bounds, independent of intervening label widths. Set `TASKMANAGER_TAB_PREVIEW` to a directory when running the cpu_compare test to inspect both themes at rest and in motion. CPU tabs keep the title, meter and scroll view in place. Only the charts fade, finishing the same 210 ms transition across rapid clicks and incoming samples. Common grids share the height of Overall, with additional rows for large topologies. Logical CPUs reflow on resize, using two rows of five on the demo at 1100 pixels. Use `--preview --animation` for a 31-second loop through the graph previews with compressed averages. Each graph and its border fade out over 105 ms and the next fades in over 105 ms. The Settings panel schedules each fade at the selected animation rate even when sampling is idle. With animation off the graph changes immediately. Preview selections follow device IDs across hardware reordering. If the destination disappears mid-fade, return to the visible source when possible. If the visible device disappears, begin the 105 ms reveal of its replacement immediately. This also applies at rest and when the last device removes a tab. A pending destination takes precedence over the CPU fallback. CPU previews use Performance’s class and NUMA averages or individual logical processors, with a separate selection for Settings. Package temperature appears only on Overall. Graphs share a timestamp history for live ages and replay offsets, including both ends of compressed columns.
Run `cargo run -p taskmanager-core --example motion -- --settings --animation`
for Appearance to Desktop and back, followed by a reversal after 100 ms. Use `--desktop --animation` for the three live meters at 500 ms. The tray picker cycles through CPU, Off, CPU + memory and all channels. Preview tracks resize from their visible widths and fade in or out over 210 ms. The page and floating panel track the next frame of both meters even between samples. The desktop icon reflects the selection immediately. Use `--sampling` for the 500 ms preview and status dot. Use `--floating` in place of `--settings` for the reversible 180 ms window fade, which follows the selected rate or snaps with motion off.

Settings → Appearance switches between English and Spanish in the page or floating
window. The choice persists and applies during recording. Spanish covers navigation,
page controls, common states and Settings. Tray, Dock, shortcut and desktop icon notices update with the selected language and retain OS details. Native error messages, some tooltips
and system-provided text can still appear in English.

Process Properties displays sampled uptime, including during replay. User CPU and Kernel CPU show lifetime times and animate each share of the process total. macOS converts Mach ticks, Linux reads stat fields 14 and 15 using CLK_TCK and Windows reuses GetProcessTimes. A zero total has no shares. The optional split survives replay and older traces keep their original totals. Older
traces without elapsed time show an unavailable value. Energy, GPU and NPU
meters and visible CPU and memory cell fills animate from the previous
reading for the same process key, even after sorting. On macOS,
libproc supplies architecture, threads, priority, Unix and Mach system calls, context switches, page faults, current and
peak footprint and disk totals for readable tasks. A final task identity
check discards these measurements if the PID has changed owners.

Linux reads signed scheduling priority and minor plus major faults from
stat. A single open process directory ties the VmHWM peak, storage bytes and read/write system calls to that identity. The Linux provider reads io once and marks unreadable counters unavailable. Click either storage total to see syscr and syscw. When both byte counters are absent, Properties shows the calls directly.
Windows reads base priority alongside thread counts. A creation-time check
on a limited-query handle precedes reading architecture, current and peak
working set, private commit, page faults and I/O totals. Click either byte total in Windows Properties to switch both cells to lifetime read and write operation counts. GetProcessIoCounters covers file, network and device I/O. Recordings without counts retain the byte totals. Set TASKMANAGER_IO_PREVIEW to a PNG path when running the process_cpu windows_io_operations test for the compact Spanish view. The native_io_operations_reach_properties test checks both cells against live counts before and after a sample on Windows and Linux.
On Ubuntu 24.04 ARM, `linux_process_times_reach_properties` checked both 100 Hz counters against getrusage and verified the exact Properties tooltips. Run
`cargo test -p taskmanager-native native_process_properties` on each OS.
Properties slides open in 210 ms. Changes to theme, language and process display preferences preserve the drawer position, metric fades and original frame deadlines for the current visit. Energy rankings retain their fades too. Run the process_motion tests for reversals, reduced motion and a pixel comparison across a rebuild. On macOS and the demo, either CPU time switches both cells to lifetime Unix and Mach calls with a reversible 210 ms fade. Click either disk total to switch the pair to lifetime task messages received and sent. Click Switches/sec to alternate with actual page-ins per second (macOS pti_pageins and demo). Hover for the lifetime total. The macOS process_fault_rate_matches test brackets both samples with Mach TASK_EVENTS_INFO and checks the displayed rate. Older traces retain switches. The three fades run independently and follow live rate changes. Use `--page-ins --animation` for the page-in transition. The same identity-checked libproc sample supplies all four signed counters. Each signed counter is checked separately. Use `--messages --animation` to capture the message transition or TASKMANAGER_MESSAGES_PREVIEW with process_cpu for the compact Spanish view. Older captures keep their original display. Use `--calls --animation` in the motion example. Each row fades in as the panel makes room, and reversing starts at the current height. Animation Off changes the layout immediately. The display font applies to process details. Hover over private memory
or I/O totals for the exact byte count. At compact widths, UTC moves into the start heading and the date retains seconds. Memory, disk and network pairs adapt together within each column. Compact transfers use R/W (L/E in Spanish) and down/up arrows, with the full wording on hover. TASKMANAGER_COMPACT_DETAILS sets a filename prefix for the process_cpu compact_process preview in both languages and fonts. Use `--properties --mono --animation`
in the motion example to preview the panel with Cascadia Code.

Processes and Users share a row menu keyed by PID and start time. Delete in the
table requests a normal exit with confirmation. The arrows, Page Up/Down, Home and End move the table's current row, held by identity. Left and Right close and open groups and branches, and Enter opens Properties or toggles a group. Replay offers inspection and path
copying. Use `--groups --animation` to preview disclosure arrows. Windows Close window
requests WM_CLOSE on one visible, unowned, titled application window. Only Force quit
requests termination rights. Windows CI checks WM_CLOSE on a real test window. Live module verification remains open.

Linux reads NUMA node links in sysinfo sample order, counts distinct package
IDs and shows a base clock when all CPUs agree. The frequency driver, governor and power preference each require complete CPU coverage.
Windows counts processor packages across groups and reports firmware virtualization when exposed. Windows reads NUMA membership across all groups. Single-group machines keep sysinfo order. On multi-group machines the Processor Information sampler pairs load and privileged time by numeric node and processor instance. The complete set must match the active count and any known node populations before indices are pinned. Subsequent gaps never shift another CPU. Only the machine total supplies aggregate load. Clock averages require complete coverage. Process CPU shares use all active processors. The Windows PDH check exercises this path even on a single-group runner. Physical multi-group verification remains open.
macOS reads package count, Hypervisor support and guest status independently. Windows still needs hardware verification.
Run
`TASKMANAGER_NUMA_PREVIEW="$PWD/target/numa.png" cargo test -p taskmanager-core --test performance numa_charts`
to render the Spanish chart with a two-node test fixture. Narrow CPU panes stack the NUMA and class charts and reserve a separate line for sample age during linked inspection. Membership tooltips group contiguous CPU numbers. If the CPU model is missing, the subtitle uses the measured logical processor count when available. Set TASKMANAGER_NODE_PREVIEW to a PNG path when running compact_numa for the 800 × 600 view with one missing reading among 80 logical CPUs.

Processor compares CPU classes and opens their charts in Performance.
Apple silicon cluster meters use non-idle IOReport state deltas. Demo clusters model independent core activity (`--processor --animation`).
Add `TASKMANAGER_CHECK_CLUSTERS=1 TASKMANAGER_PROCESSOR_PREVIEW=target/clusters.png` to the GPU test below to verify both classes.
Apple media blocks report PMP SOC Floor residency above VMIN, separate from GPU
queue utilization. Add `TASKMANAGER_CHECK_MEDIA=1` to verify AVD and AVE on M5.
Recorder prefers measured video queues (simulated in demo), then peak block residency.
The macOS GPU provider reads IOKit accelerator statistics on the sampling worker.
Renderer and tiler graphs share the timeline and preserve missing intervals in
live and recorded views. Linux supports DRM busy percentages and optional VRAM
counters. The Linux reader has fixture tests and a cross-build. The macOS provider
has run on Apple M5 hardware. On a supported GPU, run
`TASKMANAGER_CHECK_GPU=1 TASKMANAGER_GPU_PREVIEW="$PWD/target/gpu-live.png" cargo test -p taskmanager-native live_gpu_reaches_performance`
to compare 61 samples with the displayed readings and capture the last frame.

On Windows, DXGI identifies hardware adapters and PDH supplies per-engine
activity and dedicated and shared memory. DXGI supplies the maximum shared system memory separately from dedicated capacity. Performance animates each fraction only between comparable samples. Settings, snapshot dumps and recordings preserve the two limits. Process activity requires matching
PID and creation time on consecutive polls. The platform module cross-compiles
for Windows. Counter aggregation and the Performance and recorder views have
fixture coverage. Run the live check above on a Windows machine with GPU
counters to verify driver behavior. The simulated adapter in `TASKMANAGER_QUEUE_PREVIEW=target/queues.png cargo test -p taskmanager-core --test performance engine_categories_keep` exercises both limits and replay. Set `TASKMANAGER_GPU_SETTINGS_PREVIEW=target` for `--test settings_devices gpu_preview_tracks` to capture both Settings widths.

Startup apps reads launchd overrides and plist defaults on macOS. The switch
requests confirmation in the details pane and animates for 210 ms on verified
success. Edits are restricted to unambiguous non-Apple login agents in the
current GUI domain. Demo changes survive navigation. Recordings preserve
status and suppress all actions. Live macOS startup filters verified with TASKMANAGER_CHECK_STARTUP=1. Writes
are verified against the same unique, editable definition and revision. A failed change leaves the previous values read-only until refresh. The hosted macOS CI test uses a temporary definition outside LaunchAgents and a unique, unregistered label for a real launchctl disable/enable round trip. No agent is installed or launched. The mac_login_review test gives a child process a temporary HOME. TASKMANAGER_CHECK_MAC_REVIEW=read exercises the actual Startup Apps search, cancellation, changed definition rejection, refresh and switch animation in both directions without writing to launchd. On a disposable GitHub-hosted Mac the hosted mode also drives both confirmations through the native worker and checks each launchd override. TASKMANAGER_LOGIN_PREVIEW sets the file prefix for long_login_agent captures. The compact layout elides the program and definition independently and preserves the endings of long names. Windows groups commands by source and opens Startup Apps in Settings for registrations without confirmed state. Direct switches are available for existing, visible logon tasks with one trigger and one program running under the current account’s non-elevated interactive token. Tasks with a matching enabled sign-in trigger and additional triggers or multiple executable actions appear read-only under the same account restrictions. Count each task once. The ordered picker shows filenames with full path tooltips, omitting arguments. Search for any of the paths, programs or programas. TASKMANAGER_PROGRAMS_PREVIEW captures the compact English and Spanish views. A [sign-in trigger with no user specified](https://learn.microsoft.com/en-us/windows/win32/taskschd/logontrigger-userid) is read-only and labeled Any sign-in. Keep the running account separate. Search for Any sign-in or Cualquier inicio de sesión during live inspection or replay. TASKMANAGER_SIGN_IN_PREVIEW captures the compact logon_tasks test. Search for triggers or desencadenadores. The count survives recording and replay. The table sorts by scheduler path and details separate that path from the executable. Set TASKMANAGER_TRIGGERS_PREVIEW to a filename prefix when running the inventory logon_tasks tests for both compact layouts. The worker verifies the definition fingerprint and requires an editable task when it reads back the switch. Use TASKMANAGER_TEST_PWSH with the path to PowerShell to exercise the isolated scheduler and AppX fixtures outside Windows. TASKMANAGER_LOGON_COMPACT captures the 800 × 600 confirmation. The MSIX / AppX filter reads current-user desktop and UAP5 startup declarations. Shared titles include the task ID and, for collisions, the package family or application ID. Compact rows keep the final qualifier visible when it fits. Details show the program and registration separately. Manifest defaults never supply switch state. Keep streamed desktop rows. Compare both Startup folders with the desktop report, preserving resolved commands. Match by file name, then by name without the extension, then by full path. Keep personal and shared files separate. An ambiguous name withholds only the matching candidates. An unmatched title withholds additions in its folder. Both mark the folder count incomplete. If a directory listing fails after a successful query, mark only the folder count incomplete and retain files already seen. List .lnk, .exe, .com, .bat, .cmd, .url, .website, .appref-ms, .vbs, .vbe, .js, .jse, .wsf and .wsh files by path, including hidden files. Keep WSH settings distinct from scripts. Unique name matches retain the Startup file separately from the Windows command. Both are searchable. Show command and Show path reverse the detail fade in place. TASKMANAGER_SHORTCUT_PREVIEW captures the compact command view in both languages. Copy path uses the full matching file path without opening the file or resolving shortcuts. Folder names, paths and the selection heading use middle ellipses to preserve extensions and scope. Search for Windows script or Script de Windows to group VBScript, JScript and WSF files. TASKMANAGER_SCRIPT_PREVIEW sets the filename prefix for the compact startup_folder_scripts test. Search for Web link, ClickOnce, Shortcut or Executable in either language. TASKMANAGER_LINK_PREVIEW sets the filename prefix for compact startup_folder_links captures. Batch file / Por lotes matches direct files when the reported name matches the final path component. Folder descriptions are searchable in both languages. Set TASKMANAGER_BATCH_PREVIEW to a filename prefix for the compact batch_startup previews. Check Run and RunOnce for the current user and both machine Registry views even when the desktop query succeeds. Read user and computer sign-in policy lists. These read-only Registry rows show a shield and support Policy or Directiva searches. Set TASKMANAGER_POLICY_PREVIEW to a filename prefix for bilingual policy_startup previews. Match by key and value name, including the current user’s SID. One-time entries show a clock and remain searchable by Registry or Run once in either language. Set TASKMANAGER_ONCE_PREVIEW to the preview prefix for the run_once inventory test. A denied key marks only Registry incomplete when the desktop query succeeds. Preserve unexpanded commands and never infer switch state. For personal Startup folders the reader compares available Windows user SIDs locally. A different account cannot claim a matching personal file. Only the match outcome crosses into the parser, and neither SID is saved in the report. When the account is missing, machine Registry and Common Startup rows show Shared in the account column and details. Search and sort use the translated label. TASKMANAGER_SCOPE_PREVIEW sets the compact preview prefix for the shared_windows_startup test. Registry, folder and other desktop counts stay partial. Packages and logon tasks remain independent. TASKMANAGER_DESKTOP_PREVIEW sets the output prefix for both compact language previews in the inventory desktop_failure test. Incomplete sources stay marked in recordings. A partial list omits percentage rings. Information icons explain lower bounds and unknown counts in English and Spanish. Captions and counts share two aligned rows and stay in place as the rings return. TASKMANAGER_INCOMPLETE_STARTUP captures the compact view. Set TASKMANAGER_RECOVERY_PREVIEW to a PNG path when running the inventory recovery_frames test to capture the 210 ms share ring fade at 60 fps. TASKMANAGER_PACKAGED_STARTUP captures the compact view and `--packaged --animation` switches between packaged apps and Startup folder entries. Windows CI uses TASKMANAGER_CHECK_STARTUP=1 for the five live filters and read-only folder, Run, RunOnce and policy comparisons with both empty and failed desktop queries, and TASKMANAGER_CHECK_APPX=1 to compare package identities, manifest task IDs and desktop command counts against independent reads. Logs report coverage without user paths. Use TASKMANAGER_CHECK_STARTUP=packaged on Windows with at least one packaged declaration to require a nonempty set.

Linux resolves XDG autostart entries in config directory order. Changes update
writable user definitions or create and remove a TaskManager Hidden override for
a system definition. Other minimal overrides are read-only. File revisions are
checked again on both macOS and Linux before writing and excluded from recordings.
Linux write tests use temporary directories. Startup, Services, Connections,
Installed Apps and Drivers keep the old rows during refresh and preserve an
unchanged selection. Theme and language changes keep pending requests, selection fades and active filters in motion. They dismiss unsubmitted confirmations. Localized searches and scan progress update immediately. Failed reads preserve prior results. Startup and Services cards filter rows, with the
filter ring tracking the visible fraction. Changed row labels brighten over 210 ms while stationary rows and switches stay opaque. Switches follow each unique job or definition across refreshes and reverse from the current position. Selection text fades in over 210 ms while controls and confirmation prompts stay opaque. Rapid filter or selection changes share the current fade’s original deadline so labels keep brightening without flashing. Use `--service-selection` and `--startup-selection` with `--animation`. Turn off motion to snap to each result.

Connections separates a manually refreshed socket list from the live receive
and send chart. Both traces sum available interface rates per tick and leave
gaps when no interface reports a rate. The list supports six scopes and keeps
its selection while the chart advances. Public uses numeric remote addresses
outside common local and reserved ranges. The process count uses distinct
visible PIDs. macOS reads lsof fields including user and descriptor. Linux
reads ss and Windows reports TCP and UDP endpoints. Named Unix sockets
appear on macOS and Linux. Recordings retain the original four fields plus
optional socket metadata so older recordings still open.

Drivers matches loaded macOS modules to local extension bundles by ID.
Third-party labels use the bundle ID namespace. Wired totals require every
loaded value. Linked modules expand in 210 ms and resolve by load index
within the current snapshot. Search and copy include linked IDs. Finder
rechecks live bundle identity. Windows and Linux show reported states.
Use `--driver-links --animation` for a demo or `TASKMANAGER_CHECK_REPORTS=1`
with the native local_driver_panel test for a live macOS check. The loaded count matched all 269 modules reported by `kmutil showloaded` on the M5.

Services offers confirmed Start, Stop and Restart from the selected row's
details and context menu. Switches and category rings follow the result.
macOS checks user LaunchAgent paths, launchd labels and PIDs. Linux distinguishes
user and system units and only acts on eligible user jobs. Dead references to missing units are excluded. During an action or a manual refresh with a selected user service, the worker queries the exact unit if systemd has unloaded it from the wildcard listing. This keeps a stopped service available for Start using a fresh revision. A missing definition clears selection. On hosted Ubuntu, scripts/check-systemd.sh exercises cancellation, stale PID rejection, Restart, Stop, Refresh and Start with a runtime-only unit and compares the selected PID with systemctl. Set `TASKMANAGER_CHECK_SYSTEMD=1` to check system rows are read-only and compare journald with systemctl. Windows checks SCM
access and queries the service state and PID again on its open handle. The worker
checks a fresh report before sending a command and reads the result back.
Refresh retains a unique service by manager and name through PID changes and clears confirmations. Windows rejects interrupted scans and duplicate service names. Windows CI compares the selected RPC service PID with tasklist before and after refresh. The equivalent read-only macOS check passed with `TASKMANAGER_CHECK_SERVICES=1 cargo test -p taskmanager-native live_services_selection`. Commands have been tested against simulated
managers, including denial, timeout, stale identity and automatic relaunch cases.
Windows and Linux platform modules have been cross-compiled.

Installed Apps uses a split list and detail pane. The macOS provider reads
bundle and Spotlight metadata, checks for exact matches to unique bundle IDs
in five user Library folders and rechecks selected paths before moving them
to Trash. Related files start unchecked. Size marks only affect the total.
Tests use temporary bundles. The opt-in macOS check
`TASKMANAGER_CHECK_TRASH=1 cargo test -p taskmanager-native live_trash_round_trip`
passed locally. It restores a disposable bundle and preferences file via
Foundation's returned URLs and verifies the unchecked cache stayed put.
Recordings omit icon pixels and removal authority. A new snapshot clears marks, including those set during refresh.
Summary and process rankings share the table’s animated icon renderer. Late replies blend from the badge over 210 ms while respecting row opacity and reduced motion. Set `TASKMANAGER_CHECK_ARTWORK=1` to verify Finder on macOS. Live icons come from NSWorkspace on macOS, local registered DisplayIcon
resources on Windows and PNG, SVG or XPM launcher icons on Linux. Windows tests cover indexed ICO colors and alpha plus shell32 artwork through Summary. The Windows CI suite runs both checks. Linux checks
absolute paths, hicolor folders and pixmaps under XDG data roots. Unsupported
icons fall back to a badge. Recording drops icon buffers and live identity
tokens at capture time so repeated refreshes release their artwork. List
selection glides over 210 ms, with a matching title fade that survives updates to the same selection. Reduced motion
makes both immediate. Windows reads publisher, scope and estimated size.
Linux uses dpkg-query to match desktop launchers to installed packages.
The marked total counts each shared package once. The package panel lists
all matching launchers, regardless of the search filter. Eligible optional
and extra packages have an explicit system-wide removal confirmation. The
worker verifies package ownership, version and launcher membership before
and after a dpkg dry run, then requests removal via pkexec and reads back
the package database. Ubuntu CI exercises dependency refusal and verified removal in a private dpkg root. Set
`TASKMANAGER_PACKAGE_PREVIEW` to a PNG path for the package_review UI test.
Installed Apps shows animated activity while a removal or refresh is pending. Confirmation disables the actions immediately and eases the review closed.

Exact RPM owners can use a PackageKit 1.x simulation with dnf, dnf5 or zypp.
Only a single matching removal may proceed. The worker verifies the launcher set
and identity, checks the RPM label before and after a dry run, requests pkexec
authorization for that label and rechecks installed packages. A private RPM database exercises ownership, epoch checks, dependency refusal and database-only removal. On Fedora 43 ARM, scripts/check-packagekit.sh verified single and dependent removals through PackageKit 1.3.6 with DNF in simulation. Both packages remained installed.
Flatpak follows both installation roots for icons and filters duplicate exported launchers. Confirmation displays
the full reference and scope. The worker rechecks the installed commit,
requests removal of that app only and verifies the updated listing. Ubuntu ARM checks covered stale commits, removal in each private installation while retaining the other copy, and refusal without a system helper.
Set `TASKMANAGER_RPM_PREVIEW` or `TASKMANAGER_FLATPAK_PREVIEW` for the corresponding review test.

Windows offers removal for unique, eligible MSI registrations matched by
product code, name, version and installation scope to Windows Installer. Derive scope from the registry root queried. Include current-user InstallProperties records missing from Uninstall. A matching HKLM Uninstall entry and personal InstallProperties entry count as one only when both allow removal, name, version, publisher and location agree, and Installer verifies a single personal context. Keep other duplicates and restricted products read-only. Confirmation rechecks
the registration on a worker before invoking the system msiexec interactively
with the product code and /norestart. The reader never executes a registry
command. Interrupted listings cannot establish uniqueness or confirm removal. Windows CI uses TASKMANAGER_CHECK_MSI=1 to look up a registered product, search by product code, confirm in the review panel and reread the registration. A callback returns cancellation in place of msiexec for existing products. On disposable GitHub-hosted Windows runners, scripts/check-installer.ps1 runs separately with -Scope User and -Scope Shared. Each run requires a matching Installer context, keeps the product after cancellation and checks that removal clears the registration and marker and refreshes the list. [Windows CI on 38c6e03](https://github.com/larsbrubaker/TaskManager/actions/runs/49746338117/job/153246769997) used scripts/check-installer.ps1 to verify two native reviews of a disposable machine-wide MSI. Declining the Windows prompt preserved registration. Accepting it removed the product, cleared the marker and refreshed Installed Apps. Tests cover cancellation, failure, stale registrations, duplicate
IDs, reboot requests and refresh with a substitute installer. Set `TASKMANAGER_MSI_PREVIEW`
to a PNG path to render the installer_review fixture. TASKMANAGER_MSI_COMPACT and TASKMANAGER_MSI_SPANISH capture the 800 × 600 review with the full Installer action on its own line and a wrapping reminder. TASKMANAGER_MSIX_PREVIEW captures the compact review for current-user MSIX and AppX apps. The worker rechecks a unique signed package with a single Start entry and verifies its absence after removal. Store, Enterprise and Developer signatures qualify. Development mode, unsigned and protected packages remain read-only. On pushes to main, scripts/check-msix.ps1 builds a disposable signed package for a GitHub-hosted Windows runner. The test checks cancellation, confirmation, list refresh and independent removal verification. Other registrations offer Copy name and Open Settings (ms-settings:appsfeatures), followed by manual refresh.

Live load averages matched macOS vm.loadavg and Ubuntu 24.04 ARM /proc/loadavg through Performance. Ubuntu VM checks covered XDG startup overrides, user systemd controls, read-only system service listings, Debian metadata and XPM icons through Summary. A 32 MiB zswap workload registered 8,192 pages compressed and 8,192 expanded, matching the kernel counters.
[Windows CI on 5e43260](https://github.com/larsbrubaker/TaskManager/actions/runs/49421973119/job/152124461839) matched five visible packaged apps across 40 registrations, including one read-only resource-qualified app. All manifests were readable. One packaged startup declaration, two Registry commands and one Startup folder entry matched the live filters. No eligible logon tasks were present.

**Remaining work** includes physical Windows GPU and multi-group CPU checks, physical Windows desktop checks for taskbar icons and Settings, live Windows logon task switches, remaining Windows startup sources, additional counters, macOS login agent behavior across an actual sign-in, physical desktop and system service checks and interactive package authorization. Classic non-MSI uninstallers still use Settings.
The detailed sections below describe targets. Run `cargo run -p taskmanager-core --example summary`
for the current views in both themes and `cargo run -p taskmanager-core --example motion`
for animated layout and paint timings. The native `gpu_pages` example exercises both themes at 1× and optionally 2× on an offscreen GPU target. On Apple M5 Metal the 1× mean fell from 5.67 to 2.84 ms and p95 from 22.40 to 6.28 ms over 1,020 frames. The renderer separates grid directions, skips offscreen plot geometry, draws chords for rises up to one physical pixel and reuses immutable dot-matrix headings. These timings exclude presentation. With `--switches --2x`, repeated first frames on the same M5 averaged 9 ms for Summary, 12 ms for Performance and 7.4 ms for Settings after switching native page labels to shared text masks, skipping clipped device faces and batching dot-matrix circles. Performance now defers painting fully clipped static statistic cards until they enter the viewport. On M5 Metal at 2× the first visit took 17.08–17.94 ms in three runs before and 15.16–16.08 ms in five runs after. Light and dark Performance captures matched byte for byte. The full 1,020-frame mean varied from 2.74 to 2.82 ms. Use `--many-cores --2x` for 128 simulated logical CPUs, with 20 sample frames and 120 intervening frames per page. Deferring hidden titles reduced mean sample frames from 50–56 to 43 ms on Performance and from 55–56 to 44–46 ms on Processor across two alternating M5 runs. With eight or more CPUs, full fixed-scale histories with solid lines and fitted spacing can reuse the moving interior of each small GPU chart. A pool of 64 textures bounds memory use. The two ends and the settled frame are drawn from the readings. At 2× on M5 Metal the mean between samples dropped from 32.89 to 8.26 ms on Performance and from 39.34 to 8.54 ms on Processor. Sample frames still averaged 47 ms in that run. For segments up to six physical pixels wide, a chord now replaces curves with up to two pixels of rise (under 0.29 px of vertical deviation). In a separate 2× comparison this reduced mean sample frames from 43.87 to 13.65 ms and from 45.22 to 14.52 ms respectively. Add `--bursty` to mix idle cores, variable loads and spikes. Across two comparisons with that workload, sample frames fell from 44–46 to 36–43 ms and from 48–50 to 38–45 ms. The CPU grid spreads periodic texture rebuilds across the first tenth of each slide and reuses flat, full histories while the inspection cursor keeps moving. On M5 Metal with the eased axis and `--many-cores --bursty --2x`, sample frames fell from 15.84 to 12.97 ms on Performance and from 19.23 to 15.21 ms on Processor. The first six intervening frames averaged 9.75 and 10.35 ms, up from 9.53 and 10.18 ms.
Add `--full-slide` to render every intervening frame at a virtual 60 Hz for 20 seconds per page. In one run, subsequent sample frames averaged 13.01 and 13.50 ms. The first Processor frame took 48.25 ms and one intervening frame on Performance exceeded 16.67 ms. Set `TASKMANAGER_GRID_FRAMES` to a directory to save eight frames per page outside the timing loop. Compared with the same curves drawn directly, moving frames differ slightly from fractional texture sampling and settled frames match exactly. For solid per-core GPU charts, a single antialiased triangle strip now draws the stroke and glow together. Rounded joins contain sharp reversals. Dashed and software traces retain the path renderer. On M5 Metal at 2× with 128 simulated CPUs, bursty loads and full slides, the first Processor frame fell from 46.03 ms to 13.92–13.93 ms across two runs. Subsequent Processor sample frames averaged 5.88–5.95 ms and intervening frames averaged 2.95–2.98 ms. The benchmark prints layout, paint and submission times separately for the first sample. This exercises rendering only. Windows processor groups require separate hardware verification. Use `-- --summary --animation` for
a minute of history or `-- --compressed --animation` for four minutes of
simulated activity with the bucket transitions visible. Append `-- --animation` for a looping Flight
Recorder PNG in `target/motion`. Add `--sidebar --animation` for the Settings sidebar slide, `--nav` for page navigation, `--power` for sensor readings or
Use `--devices` for CPU and memory, `--device-scroll` for a jump from CPU to Fan 1,
`--classes` for the CPU cycle through Core classes, Logical CPUs and Overall, `--energy` for process demand, `--thermals` for sensor history or `--storage` for disk and network
activity. Use `--users` for owner usage bars, `--sessions` for login records, `--startup` for startup switches, `--startup-filters` for animated category changes
or `--properties` for the process details pane. Use `--services` to exercise a
confirmed stop and start on the demo machine. Use `--apps` to toggle a size mark
and open and cancel the demo uninstall review. Use `--app-selection` to
switch between Chat and Code Editor. Use `--drivers` to switch
between two driver rows with different shares of wired memory. Use
`--connections` to switch between established connections and all sockets
while the system traffic traces advance. Use `--benchmarks` to run the portable
score suite locally and animate switches between completed measurements. Dial hands and rim markers leave the scale clear. The dot-matrix readout switches to fitted text at small sizes. Compact dials move their titles and units outside the face. System Info and Benchmarks move the selection fill and marker together, including on reversals. Test rows adapt to available height and history stacks when needed. Use `cargo run -p taskmanager-native --example cpu_benchmark -- --compact --animation` for live desktop CPU passes. Benchmark captures buffer changed pixels against the initial frame, reducing cadence only when the 150 MiB storage budget is reached.
Run `cargo run -p taskmanager-core --example desktop_settings` to render the
Desktop and Updates sections without invoking OS integrations or GitHub. The opt-in
`cargo run -p taskmanager-native --example desktop_smoke` opens a temporary
window and briefly requests the global shortcut without saving preferences. The separate `window_settings` example checks rapid theme changes and Always on Top in a hidden window. On macOS it verifies the AppKit appearance and level after each change, including a return to the same pinned theme before the next idle pass. The Dock receives 128- and 256-pixel sRGB bitmaps at 128 points. The macOS check reads back all seven modes at the display scale, tests channel order at 32, 64, 128 and 256 pixels, changes language and readings independently, then compares the original pixels and accessibility description after switching Off. Windows CI checks the native topmost style, the fixed title icon and the restored taskbar icon after switching Off. It draws all seven taskbar meters over black and white through GDI, checks their channel colors and order at 16, 20, 24, 32 and 64 pixels and compares opaque and transparent pixels at the original 64 pixels with the demo readings. The compact Spanish Desktop render checks both previews beside their menus and both hints for clipping. Empty segments retain a dim channel tint at zero load. Set TASKMANAGER_SETTINGS_PREVIEW to a directory for the light, dark and desktop demo renders and the Windows meter strips. CI keeps the settings-windows artifact for seven days.

License MIT. Repo github.com/larsbrubaker/TaskManager (rust-apps submodule).

The visual targets live in `reference/` (gitignored, see `reference/README.md`): captures
of TMOG 1.0.x running on Lars's Mac (light theme, real data) are the primary reference;
tmog.org screenshots are secondary. Our Dark theme is our own (agg-gui Dark plus our channel
palette), not a copy of TMOG's dark look. "Close, not pixel perfect": same layout,
proportions, type, colours and meter/graph look; data and exact pixels may differ.

---

## 1. Ground rules for the clean room

- **Design only.** Inputs are screenshots, the public website copy and using the app as
  a user. No disassembly, no resource extraction, no copying of TMOG's strings beyond
  ordinary UI words ("Processes", "Memory usage"), no TMOG wordmark or logo.
- **Our own identity.** Product name *TaskManager*; our own logo (three flat LED meter columns in
  the CPU, memory and GPU channel colours beside the word; deliberately not a glowing
  heartbeat like TMOG's mark); our own app icon.
- **No Pro tier.** Every one of TMOG's pages is a live, free feature in ours. There is no
  upgrade banner, licence key, "Get PRO Version" link or SAMPLE watermark.
- **No phosphor themes, no popout skins.** We ship agg-gui's **Light** and **Dark**
  themes plus *Match System*. Instrument colours (CPU green, memory magenta, GPU blue,
  energy yellow, thermals orange, NPU red/amber) are fixed per channel and tuned per
  theme.
- **Instrument, not ornament.** We adopt TMOG's published measurement principles because
  they are good engineering, not because they are TMOG's: every reading carries an
  availability state; we never show a zero we did not measure; a stopped measurement
  leaves a gap in a graph; a PID is paired with its start time so an action cannot hit
  a recycled PID; no telemetry leaves the machine.

## 2. The window (shared chrome)

Reference: every `reference/app/*.png`.

```
┌────────────┬──────────────────────────────────────────────────────────────┐
│ ● ● ●      │ [▯] Page Title (title font, ~32 pt)        [page actions]    │
│ Summary    ├──────────────────────────────────────────────────────────────┤
│ Performance│ ⓘ notice banner (optional, dismissible)        [Yes][No] ✕  │
│ Processes  ├──────────────────────────────────────────────────────────────┤
│ System Info│                                                              │
│ Startup    │                     page content                             │
│ Users      │                                                              │
│ Services   │                                                              │
│ ── MORE ── │                                                              │
│ Power&Freq │                                                              │
│ Processor  │                                                              │
│ Recorder   │                                                              │
│ Connections│                                                              │
│ Installed  │                                                              │
│ Drivers    │                                                              │
│ Benchmarks │                                                              │
│            │                                                              │
│  ~logo~    │                                                              │
├────────────┼──────────────────────────────────────────────────────────────┤
│⚙ Settings │ ☀/☾ theme │ ● Providers healthy · 542 processes │ IP … │ Gen 81 │ ● ■ ● │
└────────────┴──────────────────────────────────────────────────────────────┘
```

- **Sidebar** (~240 pt wide, agg-gui's panel colour for the current theme): one
  row per destination on a ~36.5 pt pitch, Font Awesome icon + label (~14 pt in Noto Sans; the
  reference's cap height is ~10 pt), rounded ~34 pt selection pill in the theme's selection colour. TMOG splits the list with a small "PRO" divider; ours keeps the
  divider as a plain group separator labelled **MORE** (we have no Pro).
  The logo sits near the bottom; below it, a footer row with **Settings** and
  a **theme** button (sun/moon) that switches agg-gui Light / Dark. TMOG's Colors
  popover is not reproduced.
- **Title bar row** (~53 pt tall, a separator line under it): sidebar toggle icon, then the page title, large, in agg-gui's default font. Page actions on the right: a filter field ("Filter by name, user, or PID"),
  a view combo ("Process View"), Reload, Export…, Reset, Start, depending on page.
- **Notice banner**: pale blue strip with an info icon, message, and optional
  Yes / No / ✕ — used for one-time questions (e.g. "Open TaskManager with
  Control-Shift-Escape?" on Windows/macOS/Linux where we can register it). Built on an
  agg-gui banner widget (add one to agg-gui if missing).
- **Status bar** (~36 pt tall, level with the sidebar footer): green dot + "Native providers healthy" (or which provider is degraded),
  process count, primary IP, sample **Generation N** (monotonic sample counter), and on
  the right the Flight Recorder transport: record (red LED), stop, live indicator and a
  VFD time readout `00:00:00.00` while recording or replaying. Narrow layouts use #N and prioritize provider warnings over addresses. Hover for the full status.
- Window: native title bar (traffic lights on macOS). Minimum 1100 x 700 pt; default
  1242 x 791 pt (the reference window). Window size and position remembered.

## 3. Instrument widgets (custom, in `taskmanager-core/src/ui/instruments/`)

These carry the look and get the most care. Each is a reusable agg-gui widget with a
headless test and a screenshot example.

| Widget | Look (references) | Used by |
|---|---|---|
| **SegmentBar** | Row (or column) of rounded LED cells; lit cells in the channel colour with a soft glow ("bloom"), unlit cells dim (dark grey in Light, channel colour at ~15 % in Dark). Optional colour ramp across the bar (green → yellow → red for CPU on Performance). Value text to the right in the channel colour (`32.8%`). | Summary tiles, Performance headers, Summary column meters (vertical), Flight Recorder, Benchmarks |
| **ColumnMeters** | 4 vertical SegmentBars under small coloured labels (CPU, Power/Clock, Temp, GPU) with readings below. Optional VFD header (`SYS 14.8W`). | Summary |
| **TraceGraph** | Scrolling time series on a fine grid (major + minor lines), border in the channel colour, line in the channel colour with glow, optional filled area, left-pointing ▸ marker at the newest sample on the right edge. Several series per graph (utilisation green, kernel red, temperature orange) with independent axes (left %, right °). Gaps where samples are missing. Optional "compress older history" x-scale (1x/2x/4x/8x regions). Min/max labels in a corner (`20.5 GB` / `18.5 GB`). | Everywhere |
| **MiniGraph** | Small TraceGraph without labels, rounded border, for list thumbnails (Performance device list, per-core grid cells with a `CPU 4` caption). | Performance, Processor page |
| **VfdText** | Vacuum-fluorescent dot-matrix / segment text: cyan or blue glowing glyphs on a dark navy panel with unlit segments faintly visible (`CPU OVERVIEW ……… 35%`, `TOP 14 CPU PROCESSES`). Our own glyph table, drawn as vector cells. | Summary card headers, Benchmarks readouts, status-bar clock |
| **MetricTile** | Card: icon + title (large) + headline value in channel colour, subtitle line, SegmentBar along the bottom. Pale channel-tinted background in Light. | Summary bottom row |
| **StatGrid** | Label (small grey) over value (bold) cells in 4 columns, and a two-column "key: value" spec table. | Performance detail areas |
| **Gauge** | Round analogue dial: chrome bezel, dark carbon face, white ticks and numerals, red needle with hub, embedded VfdText readout and unit label (`Mops/sec`). Animated needle. | Benchmarks |
| **UsageCell** | Table cell whose background is a horizontal fill proportional to the value, tinted green for CPU and memory, orange for high memory (Users), red rows for exited processes. | Processes, Users |

Every instrument reads its colours from the theme's **ChannelPalette** (Light/Dark
values per channel: cpu, kernel, memory, gpu, npu, disk, network, energy, thermals) and
follows the agg-gui theme (Light or Dark). No saturation, bloom, mono or VFD
settings: the glow and VFD look are fixed.

Fonts: agg-gui's default face (Noto Sans) everywhere, titles set large; no bundled title font;
Font Awesome 4.7 icons by code point (`fonts::fa`); VfdText draws its own glyphs.

## 4. Telemetry architecture

### 4.1 Readings never lie

```rust
pub enum Reading<T> {
    Value(T),          // the provider measured this
    Unavailable,       // supported here, but no sample this tick (permission, sensor busy)
    Unsupported,       // this platform / machine cannot measure it
}
```

UI rules: `Value(0)` shows a real zero (`0 B/sec`, `0.0%`), as the
app captures do; `Unavailable` shows "Unavailable"; `Unsupported` shows "—" or hides the
row; graphs break the line across non-`Value` samples.

### 4.2 Samples and history

- One **Sampler** owns the providers and produces a `Snapshot` per tick (default 1 s,
  Settings → Graphs offers 500 ms or 1–5 s and persists the interval): system totals, per-CPU, memory composition, per-disk, per-NIC,
  GPU/NPU, power, thermals and the process table. Each snapshot gets the next
  **Generation** number.
- **History** keeps a fixed-capacity ring per series (`Reading<f32>`, 3600 samples by
  default), plus the compressed-history view (older samples averaged into 2x/4x/8x
  buckets aligned to the absolute sample count; a bucket with no values stays a gap).
  `HistoryStore` maps `SeriesId` → `History` and pushes into every series each tick
  (`Unavailable` for a device that vanished, back-fill for one that appeared).
- Static facts (CPU, memory, disks, NICs, GPU/NPU) are a separate `MachineInfo`, read
  when the sampler starts and on refresh.
- Production and consumption are split: `SampleProducer` (owns the provider; drift-free
  schedule, due time += interval, resync only when a whole interval behind; stamps
  generation and health; keeps vanished processes as `Exited` rows for 3 s; when a
  listing fails, `processes: Reading<ProcessTable>` comes back non-`Value` and the last
  table is carried forward with live values `Unavailable`, never as a mass exit) emits
  `Arc<Snapshot>`; `TelemetryState` (latest snapshot, `HistoryStore`,
  `Arc<MachineInfo>`, health) ingests them. `Sampler` composes both on one thread.
- Natively the `SampleProducer` runs on a worker thread and hands `Arc<Snapshot>`s to
  the UI's `TelemetryState` through a bounded channel. The worker wakes agg-gui's UI
  queue. The host drains the channel before layout so the first frame can show the new
  readings. Idle passes still drain it when painting is suspended or a sample arrives
  during paint. Both demo shells step the `Sampler` from the frame clock.
- Native and browser layout and paint share one UI timestamp per frame. A slow
  frame cannot split linked cursors across adjacent samples. The host clock
  resumes before the event loop checks the next animation deadline.

### 4.3 Providers: the platform seam

`trait TelemetryProvider: Send` (core: `machine_info()`, `sample(now) -> Snapshot` with
every field a `Reading` and rates computed by the provider, `health()`), and
`trait PlatformServices` (core) for actions and inventories (M1 has `is_demo`,
`end_process`, `open_url`; the rest arrive with their milestones). `PlatformServices` is
`Send + Sync`; a platform's provider and services share state through `Arc<Mutex<…>>`
(so ending a demo process removes it from the next demo snapshot):

- actions: end task / force quit (identity-checked, see 4.4), reveal in file manager,
  open URL, enable/disable startup item, start/stop service, uninstall app (to Trash);
- inventories: system info categories, startup items, users, services, installed apps,
  drivers, connections, sensors, volumes;
- `is_demo()` so widgets never `cfg` on the target.

Implementations:
- Demo platform (core, all targets, `platform/demo/`): `demo_platform(seed) ->
  (DemoProvider, DemoServices)` over one shared `Arc<Mutex<DemoMachine>>`; a
  deterministic simulated machine with plausible load curves, process churn (processes
  start and exit), ~540 processes, and every inventory filled. Seeded, and its clock is
  the time since the first sample, so tests and screenshots are reproducible. Ending a
  root-owned demo process returns `PermissionDenied` (the demo user may not signal it);
  ending any other process also removes its descendants (an app's helpers quit with it).
- `NativePlatform` (taskmanager-native): `sysinfo` for the cross-platform base (CPU,
  memory, processes, disks, networks, users, components/temperatures), plus per-OS
  modules for what sysinfo lacks:
  - **macOS**: `host_processor_info` per-CPU kernel/user split, `vm_statistics64`
    (wired, compressed, pressure), IOKit for GPU utilisation, battery/AC and SMC power
    where readable, IOReport for P/E cluster and media-engine residency where readable
    without root, `launchctl`/plists for startup items and services, `kextstat`-style
    listing via `KextManager` for drivers, `proc_pidinfo` + `proc_pidfdinfo` for sockets,
    `/Applications` bundles for installed apps, `system_profiler -json` for System Info.
    Apple silicon refreshes retained HID probes every tick, excluding PMU calibration references.
    Rediscover on inventory reload, once a minute, on an empty scan or after a lost reading.
    With `TASKMANAGER_CHECK_TEMPERATURES=1`, the native inventory test compares probe IDs across rediscovery.
    On M5, four alternating 12-sample release runs (first reading excluded) averaged 55.0 ms for sensors, down from 59.1 ms. Both builds reported 47 sensors. Whole-sample CPU averaged 21.6 ms versus 21.9 ms.
  - **Windows**: PDH counters (per-CPU kernel time across groups, page activity, disk active time), DXGI and PDH for
    GPU engines, `GetSystemPowerStatus`, Services via the SCM, startup items from Run keys
    and the Startup folder, installed apps from Uninstall keys, drivers via
    `EnumDeviceDrivers`/SetupAPI, TCP/UDP tables via `GetExtendedTcpTable`, WMI for
    System Info.
  - **Linux**: `/proc` and `/sys` (stat, meminfo, PSI pressure, diskstats, net/dev,
    hwmon, powercap RAPL, cpufreq), systemd over D-Bus (`busctl`/zbus) for services,
    XDG autostart for startup items, `/proc/net/{tcp,udp}` for sockets, `lsmod` data from
    `/proc/modules` for drivers, `.desktop` files + dpkg/rpm/flatpak for installed apps,
    DMI from `/sys/class/dmi` for System Info.
- Pure parsing for every one of these formats lives in the core (`platform/parse/…`) so
  it is unit-tested on every OS from fixture text.

### 4.4 Process identity

macOS reads the process list, parents, real owners and creation times in one `KERN_PROC_ALL` snapshot. The sampler checks its own identity against libproc and falls back to sysinfo on a failed or invalid snapshot. It reads current executable paths with `proc_pidpath` and accepts task counters only when the task PID and creation time match. Reveal reads the path again between two identity checks.
Process CPU and disk totals share a single lookup by process key. Each counter keeps its own gaps. On M5, calculating rates for 850 rows fell from 113 µs to 28 µs per tick (`TASKMANAGER_STATS=1 cargo test -p taskmanager-native process_rates_for_a_full_table -- --nocapture`). This timing excludes OS queries.
With TASKMANAGER_STATS=1 the first phase breakdown measures elapsed milliseconds and the second measures CPU milliseconds. Use --dump-snapshot to isolate the sampler from rendering. On macOS, residency covers CPU cluster and media counters, and smc covers fan, temperature and power probes. On M5 with about 815 processes, two alternating release comparisons using `TASKMANAGER_STATS=1` and `--dump-snapshot 9` averaged 11.5–11.6 ms for process collection after warm-up, down from 23.1–23.7 ms. Overall sampler CPU time averaged 21.2–21.3 ms per sample and remains above the idle target. Reusing the Darwin process table buffer reduced just the kernel table read from 139 to 102 µs on average across five isolated runs of `TASKMANAGER_STATS=1 cargo test -p taskmanager-native repeated_table_reads -- --nocapture`. Each tick reads fresh records and retries once with a new size if the table outgrows the buffer. macOS collects IOReport and SMC readings before waiting for HID thermometers while preserving the sensor order in snapshots. On M5, four release runs (original, changed, changed, original) of `TASKMANAGER_STATS=1 taskmanager --dump-snapshot 9` averaged 23.59 ms before and 20.83 ms after per sample in CPU time, excluding the first sample of each run. Residency fell from 7.81 to 4.66 ms. These timings exclude rendering and vary with system load.

`ProcessKey { pid, start_time }`, where `start_time` is the OS's fine-grained creation
stamp, monotonic within a boot (Linux `/proc/<pid>/stat` starttime ticks; macOS
`proc_pidinfo` start `tv_sec`+`tv_usec`; Windows `GetProcessTimes` creation FILETIME).
sysinfo's one-second wall-clock `start_time` is not enough: a pid reused within the
same second would keep its key. Every action takes a `ProcessKey`, re-reads the target's
start time immediately before acting, and refuses (with a toast) if it changed. Selection
in tables is by `ProcessKey` too, so a recycled PID never inherits a selection.

## 5. Screens

Each section names its reference capture. "Card" = rounded panel with a 1 pt border on
the window background.

### 5.1 Summary — `app/01-summary.png`
Top row, three cards:
1. **Column meters**: VFD header `SYS 14.8W`; four vertical SegmentBars CPU (green),
   Power (red), Temp (yellow/amber), GPU (blue); readings below (`35.1%  14.8 W
   57.6 °C  26.0%`).
2. **CPU Overview**: VFD header `CPU OVERVIEW … 35%`; legend Utilization (green),
   Temperature (orange), Kernel (red); TraceGraph with 0–100 % left axis and 0–110°
   right axis; footer "10 logical processors · 35.1% · 14.8 W" and "Speed Auto".
3. **Top N CPU processes**: VFD header `TOP 14 CPU PROCESSES`; table PID, app icon +
   Name, CPU (green), Memory; alternating row tint; N fits the card height.

Middle: **Memory Utilization** card spanning the width: vertical magenta SegmentBar with
`83.8%` under it, TraceGraph with min/max labels, title and `20.1 GB / 24.0 GB`, footer
Available / Cached / Swap.

Bottom: four MetricTiles — Network (blue, rate, link speed and utilisation), the primary
disk by model name (green, %, R/W, SMART health), NPU (red/amber), and **System
Pressure** (CPU queue, memory pressure, I/O, headline NORMAL/ELEVATED/CRITICAL with a
green→yellow→red bar). The older layout (website) shows six tiles in two rows (Disks,
Network, Energy, GPU, NPU, Thermals); the tile set adapts to window height. Performance → Memory and Settings → Graphs → Memory → System pressure share a percentage scale and omit unmeasured series. macOS can show RAM pressure on its own. TASKMANAGER_CHECK_RAM_PRESSURE=1 verifies both views against kern.memorystatus_level. Linux and demo show CPU wait time, RAM and I/O stalls with linked Memory history. The Summary CPU card and linked CPU history show ready threads on Windows and demo, running plus ready threads on Linux. The Ubuntu ARM VM check compared /proc/stat procs_blocked with Performance and Settings. Repeat with TASKMANAGER_CHECK_LOAD=1 cargo test -p taskmanager-native linux_scheduler_reaches. Performance and Settings also plot 1-, 5- and 15-minute load averages from getloadavg on macOS and /proc/loadavg on Linux. The demo applies elapsed-time exponential smoothing to active and queued work. Only recordings with measured history show this comparison. Use `--queue --animation` to inspect all three plots after a CPU burst. Run `TASKMANAGER_CHECK_LOAD=1 cargo test -p taskmanager-native live_load_average` to compare with the OS and verify the displayed precision.

### 5.2 Performance — `app/02-performance-*.png`
Left: device list (~470 px at 2x), one row per device: icon, large name, two grey
subtitle lines, MiniGraph thumbnail on the right; selected row is a solid accent pill
with white text. Devices: CPU, Memory, GPU n, NPU n, each physical disk (or "Disks"
combined), Network (combined, or per interface), Energy, Thermals. Both panes retain their scroll positions through Settings. The device marker and viewport move together across appearance changes. The detail fade, CPU plots and tab markers adopt a new frame rate without restarting. Motion Off settles them immediately.

Right: detail page for the selected device. Common header: large device name (~48 pt),
a long SegmentBar with the headline value at the right in the channel colour, a subtitle
line, then the graph area and a StatGrid. Readings, link meters, GPU engines and disk activity charts wrap to the pane width even while paused. Address cards reserve extra space for MAC and IPv6 values.
- **CPU**: "% Utilization by processor class" with a *Core classes* menu (Overall /
  Core classes / Logical processors / NUMA): Super/Performance and Efficiency cores
  side by side, or a grid of per-logical-CPU MiniGraphs. StatGrid: Utilization, Speed,
  Processes, Threads, Up time; spec table: base speed, cores, sockets, logical
  processors, virtualization, VM, L1/L2/L3, frequency driver/governor, power preference. On Apple silicon, hover over L1 or L2 for cache counts and sizes by core class. System Info includes the breakdown in reports. Only complete levels contribute package totals.
- **Memory**: big magenta TraceGraph; StatGrid: In use, Available, Committed, Cached,
  Swap used/available/total, Speed, Slots used, Form factor, Type, Compressed, Wired,
  App memory, Pressure, Pressure load, Page ins/outs. Inventory uses System Profiler or readable SMBIOS arrays. The usage graph grows with window height. In use, Available, Cached and Swap used sit directly beneath it and wrap into pairs at narrow widths. Swap activity uses Mach or Linux pswpin/pswpout. Compression activity uses Mach or Linux zswpout/zswpin, excluding writebacks. Set `TASKMANAGER_CHECK_ZSWAP=idle` for a baseline or `active` with an external workload that compresses and reads pages back during the six-second test. The compressor chart compares original and occupied bytes on macOS and Linux with zswap. Windows and Linux compare committed bytes with the current commit limit, allowing overcommit. Performance and Settings also plot the Windows peak since boot on the same scale. Gaps remain unavailable and recordings without peaks retain the two original traces. The Windows CI job uses TASKMANAGER_CHECK_PDH=1 to compare live kernel CPU, queue, commit, page I/O and fault readings with the displayed values. Set TASKMANAGER_PEAK_PREVIEW to an absolute PNG path when running the settings_paging test for the compact Spanish legend. Set `TASKMANAGER_PDH_PREVIEW` to a PNG path for the Windows counter fixture. Run the motion example with `--compressor --animation` to inspect it alongside paging and pressure. Mach and Windows PDH provide page I/O and copy-on-write faults, Linux reports major faults. Linked charts show counts per sample. macOS reads RAM usage, composition and page activity from one Mach reply per tick. Tagged pages compares resident bytes with the original size of compressed tagged pages when Mach reports a tag storage region and both counters. TASKMANAGER_CHECK_TAGGED=1 with tagged_pages_match_vm_stat_in_memory_and_settings verified both views against vm_stat on an M5. Set TASKMANAGER_TAGGED_PREVIEW to an absolute file prefix when running settings_paging for the Spanish previews. Page backing charts anonymous and file-backed bytes from that reply before moving purgeable pages to cache. The optional recording field shares the memory cursor in Performance and the byte scale in Settings. Inspect with `--backing --animation`. Memory composition compares app and wired memory with compressed RAM when available. Performance and Settings use the same byte scale and reconstruct the chart from recorded readings. Run the motion example with `--composition --animation` for the linked cursor. The macOS page list check also compares these three figures with vm_stat at display precision. Memory cache shows cached bytes and their purgeable subset from the same Mach reply. Older recordings omit the chart. Free pages splits the Mach free count into unused RAM and speculative read-ahead in both views. Inspect with `--free-pages --animation`. Run `--cache --animation` or use the page list check below to compare both figures against vm_stat on macOS. Page lists compares active and inactive bytes on macOS and Linux using the same Mach or meminfo sample. On Linux, Active and inactive by type adds the two lists separately for anonymous and file-backed pages. This excludes unevictable pages. Both views and recordings keep these histories separate from Mach page backing. Each sum requires both components. Set TASKMANAGER_LIST_PREVIEW to an absolute PNG path when running settings_paging for the compact Spanish preview. Run `--page-lists --animation` for the linked cursor or set `TASKMANAGER_CHECK_PAGE_LISTS=1` for a live comparison against vm_stat or /proc/meminfo at display precision. Page creation compares zero-filled pages with copy-on-write faults in Memory and Settings (`--creation --animation`). Compare zero-filled, reactivated and purged pages (`--reuse --animation`) and translation faults with vm_stat at 1 s and 500 ms. The live check requires consecutive fresh Mach snapshots because XNU can return cached statistics. Activity charts stack and pressure legends wrap in narrow panes.
- **GPU**: linked utilisation, engine and memory graphs with separate dedicated and shared histories where reported (`--gpu --animation` and `--gpu-memory --animation`), model and cores. GPU and NPU histories share spare window height across their plot rows and leave room for wrapped statistics.
- **NPU**: active residency, average and peak, hardware block count and linked power for single-NPU captures with an ANE power sensor (`--npu --animation`). Settings shares the two scales and cursor behavior with Performance. Run graph_inspection with TASKMANAGER_NPU_SETTINGS_PREVIEW set to a directory for wide English and compact Spanish captures. Performance and System Info read physical Neural Engine cores from IOKit on supported Macs. Run TASKMANAGER_CHECK_ANE=1 cargo test -p taskmanager-native live_neural_core_count to compare the panel with ioreg (16 on the M5). When only physical cores are available, the numbered grid and its type scale with the window. A separate watts chart shares spare height when measured. Live powered block counts remain outstanding. On the tested M5, ANE timing buckets stayed empty and the energy counter did not advance.
- **Disk**: "% Active time" graph and "Disk transfer rate" graph; read/write speed,
  totals, active time, response time, capacity, formatted, system disk, type.
  Performance and System Info show logical device block size alongside capacity when available. Older traces and mounted-volume fallbacks omit it. Set TASKMANAGER_CHECK_BLOCK_SIZE=1 and run live_disk_block_size to check the rendered value against diskutil, lsblk or Win32_DiskDrive. Linux weighted I/O milliseconds and Windows PDH supply average queue depth alongside directional latency in Performance and Settings. Disk and Network can switch the second plot between event rates and average sizes without moving the other plots. The marker and chart fade use the same clock as CPU view changes. Hover links both directions to throughput. Run the motion example with `--request-size --animation` and `--packet-size --animation`. Performance and Settings also chart read and write errors and driver retries per second when the source provides cumulative counters. The demo models a fault-free disk. Missing or reset counters leave gaps. TASKMANAGER_CHECK_DISK=1 with physical_storage_reaches_performance verified 36 directional event rates over nine intervals on an Apple SSD. Run the motion example with `--disk-events --animation` or `--network-events --animation` for animated tab changes and linked cursors.
- **Network**: throughput graph with adaptive scale; receive/send, totals, interface,
  connection type, hardware address, IPv4/IPv6; "Connection details…" (opens
  Connections). Receive and send drops are separate from errors. Performance and Settings show multicast packets per second with linked cursors. macOS supplies both directions and Linux supplies receive only. Windows non-unicast totals also include broadcasts and are excluded. The MTU check verified 44 directional multicast totals and rates on 22 macOS interfaces. Average packet sizes use byte and packet rates from the same sample, with idle directions unavailable. Performance and System Info show the configured interface MTU in bytes when known. Older traces omit it. TASKMANAGER_CHECK_MTU=1 checks the live Performance readings against ifconfig, ip link or GetIfEntry2. macOS uses interface MIB counters, Linux reads /proc/net/dev with a sysfs fallback and Windows uses GetIfEntry2. Set TASKMANAGER_CHECK_DROPS=1 to check both totals in Performance. Verified on 22 macOS interfaces and three Ubuntu 24.04 ARM interfaces. The Linux sysfs fallback also passed with nonzero drops.
- **Energy**: power consumption graph; three status chips (Thermal state, Power mode,
  Power source); "Processes with the highest estimated energy demand" as name + bar +
  score rows, with a footnote on how the score is estimated.
- **Thermals**: hotspot graph with °C scale; chips Thermal pressure and Hotspot; a
  2-column grid of "Temperature sensors" cards, each a MiniGraph with name and reading.

### 5.3 Processes — `app/03-processes.png`
Header actions: **Process View** combo (Process View / Flat / By user) and a filter
field. Table columns Name, PID, Status, User name, CPU usage, Memory usage (sortable;
active sort column bold with chevron). Grouped into **Applications (n)** and
**Background processes (n)**; expandable children (disclosure chevrons), app icons,
UsageCell fills for CPU/memory, exited processes kept briefly in red, "Access denied"
where a value is not readable. Rows are rounded pills on a light background.
Bottom **details pane** for the selection: name (PID), executable path, and five
columns Identity (parent, user, status, architecture), Lifetime (started, uptime,
threads, priority), Processor (CPU, CPU time, GPU, NPU), Memory (footprint, private,
peak, page faults), Disk (reading, writing), Network (throughput). Linux Properties reads RssAnon, RssFile, RssShmem and VmSwap alongside VmHWM. Select anonymous RAM or swap to fade to file and shared RAM. The optional memory_detail recording field preserves gaps. TASKMANAGER_MEMORY_PREVIEW sets an existing output directory for compact Spanish captures in the process_memory test.
Context menu: End task, Force quit, Reveal executable, Copy path, Properties. Delete confirms End task.
Before selection rank matching rows by CPU, memory, page faults/sec or context switches/sec (macOS and demo). Preview with `--processes --animation`, `--faults --animation` or `--switches --animation`. Both cards fade out for 105 ms and in for 105 ms independently. Fault rankings and Properties switch together between all faults and copy-on-write faults on macOS (pti_cow_faults) or major faults on Linux (stat field 12). The optional recording field carries the kind, total and sampled rate. The native process_fault_rate_matches test brackets the current process with Mach TASK_EVENTS_INFO on macOS or getrusage on Linux and checks the ranking against Properties. Both paths passed on macOS and Ubuntu 24.04.4 ARM respectively. TASKMANAGER_FAULT_PREVIEW supplies an existing directory for compact Spanish replay captures.

### 5.4 System Info — `app/04-system-info.png`
Left: category list with icons (Hardware Overview, Memory, Audio, Bluetooth, Camera,
Card Reader, Graphics/Displays, Controller, NVMExpress, SPI, Secure Element, Smart
Cards, Thunderbolt/USB4, USB, Power — per-OS set). Right: icon + category title,
**Export…** menu (text, JSON), and a two-column key/value table with row separators.
**Reload** runs on the sampling worker and preserves the selected category and history.
Recording and playback freeze the inventory. Export saves every section locally as
text or ordered JSON pairs. Reload and appearance changes preserve the category slide, detail fade and scroll offset. Use `--system --animation` to check category motion.

### 5.5 Startup apps — `app/05-startup-apps.png`
Filter field and count cards with a separate line for status labels. Table with state switches, name, source and command. Rounded rows continue through unused space on Startup apps, Services, Users and Processes without adding click targets or scroll range.
In narrow Windows folder and Registry rows, elide a recognizable program path before its filename. Mark omitted arguments and keep the complete command in the details tooltip. The bottom details area prompts for a selection when none is active.
The switch enables or disables editable items (with confirmation for system items).

### 5.6 Users — `app/06-users.png`
Filter field. Table User (expandable to the user's processes), Status, Processes, CPU,
Memory (UsageCell green/orange), PID. Login details fade over 210 ms. Refresh keeps the current record until a new report arrives, including on failure. A successful refresh starts at the first record.

### 5.7 Services — `app/07-services.png`
Filter field. Table Running (checkbox), Name, Description (executable), Group (plist /
unit / service group). Details area; Start/Stop/Restart in the context menu.

### 5.8 Power & Freq — `app/08-power-freq.png`
Sensor tree (TreeView with columns Sensor, Value, Min, Max): machine → CPU → groups
Temperatures / Powers / Utilization / Clocks → sensors; then GPU, disks, battery. Group
icons coloured per kind (thermometer orange, bolt yellow, gauge green, clock red). Min
and Max are tracked since launch (Reset in the title row).

### 5.9 Processor (TMOG: "Apple Silicon") — `app/09-apple-silicon.png`
CPU class, core and engine graphs share the window height. Dense grids scroll, and compact labels retain their full tooltips. Set TASKMANAGER_PROCESSOR_LAYOUT to an existing directory when running the processor_scales tests to capture three window sizes. Dark panel page. Chip name, large, (`Apple M5`), subtitle with core counts. One card
per core class (Performance / Efficiency, or a single class on x86) with % headline, a
class TraceGraph and a grid of per-core MiniGraphs; a **Media Engine** card with
residency graphs per block (Video encode/decode, ProRes) on Apple silicon, or GPU
engines (3D, Copy, Video) on Windows. Title "Apple Silicon" on Apple silicon Macs,
"Processor" elsewhere.

### 5.10 Flight Recorder — `app/10-flight-recorder.png`
Machine name and core summary; a transport strip (● LIVE, **Record**, **Replay…**); six
panel cards in a 2x3 grid: Performance cores, GPU cores, Neural Engine, Media Engine,
Thermals, Memory — each a TraceGraph with a small per-unit SegmentBar strip. Color by resource applies to the strips and total meters during live sampling and replay. Recording
writes our own `.tmtrace` format (versioned, chunked, zstd-compressed snapshots);
replay scrubs with the status-bar transport and drives every page from the trace
instead of the live sampler. Use `--replay --animation` in the motion example to preview 2× playback. Use `--replay-end --animation` to check the final slide after the transport stops. Compact layouts wrap the recording actions below the scrubber. Use `--fast-replay --animation` for a 500 ms capture at 4×. Transitions follow the scheduled sample time, reserving one frame before the next reading and snapping across seeks and missed samples.

Desktop v1 files store machine data and snapshot chunks with offsets from the first
sample. File I/O, compression and indexing run on a worker. The format includes
process and account names, paths and network addresses. It has no encryption.
The browser shares the playback clock and seek index. During replay, telemetry
pages read a separate history, the live sampler continues, and process actions
are unavailable. The recorder also keeps up to 256
on-demand reports (100,000 rows total) received while recording. Inventory
pages show the latest captured report as of the selected sample.
Benchmarks still run locally.

### 5.11 Connections — `app/11-connections.png`
Five stat cards (Connections, Listening, Public, Processes, System traffic with a two-line
mini chart with receive and send rates on a shared animated scale). Segmented filter (All / Connected / Listening / Public / UDP / Local IPC),
"n shown of m", visibility note, refresh. Table Application (icon by state, name, PID ·
user), Protocol (TCP/UDP + IPv4/6), State (LISTEN in green, monospace), Local endpoint
(monospace), Remote endpoint. Right detail panel: connection, endpoints, socket.

### 5.12 Installed Apps — `app/12-installed-apps.png`
Left: sortable list Name / Size with checkboxes and icons, footer "All Apps ˅ ·
n applications". Right: big icon, name + version, Editor/Opened/Modified, **Uninstall…**
(moves to Trash on macOS, uses Windows Installer or reviewed AppX removal on Windows), Related Files (n) list of
support files outside the bundle.

### 5.13 Drivers — `app/13-drivers.png`
Dark panel page. Drivers and Connections use rounded alternating rows and a sliding filter underline that reverses from its visible position and settles immediately with Motion Off. Inspect with the motion example using --drivers --animation or --connections --animation. Four stat cards (Drivers, Loaded, Third-party, Wired memory) align share rings with totals and shorten long counts only when needed. The segmented
filter (All / Loaded / Not loaded / Third-party / Extensions), "Updated <time>",
refresh. Table Driver (name + bundle id), State, Version, Wired, Vendor; selected row is
a solid accent pill. Right detail panel with key/value list, an info note (e.g. "System
Integrity Protection does not permit unloading…"), **Reveal in Finder**, **Copy
Details**.

### 5.14 Disk Space (retired)
Folder scanning and file maps belong to HDTreeMap. Rust Apps launches it independently.
Task Manager retains disk telemetry and benchmarks. Older recordings can contain
scan metadata. Round-trip that data without presenting a scanner or file browser.

### 5.15 Benchmarks — `app/15-benchmarks.png`
Left list: CPU, GPU, Disk, Internet, **TaskManager Score**. Right: large title
("CPU Benchmark"), two Gauges (Single core Mops/sec, Multi core Gop/sec), a progress
SegmentBar, **Start**, status ("Ready"), **History** with Clear History…; **Reset** in
the title row. Our own benchmark kernels (integer/float mix, memory bandwidth, disk
sequential/random, an HTTP download test against a URL the user configures).

### 5.16 Settings — `app/16-settings-*.png`
Settings restores the section, preview graph and each graph’s source by name or device ID, independently for the page and dialog. Switching graphs preserves earlier choices across restarts. Inactive sources resolve against the live inventory when opened. The first frame opens at the selected section. Escape from a restored Settings page returns to its previous destination. Floating Settings fits the resized host and restores the previous bounds when space returns unless the user has adjusted it. Both layouts use grouped cards: **Appearance**
(Language, Temperature unit, Display font, Live dock/taskbar icon, menu bar/tray item
and its contents, Animation rate with Match System, Off or 30/60/120 fps, Show Settings as a dialog);
**Graphs** (Color keyed graphs, Dashed lines on summary graph, Smooth graph curves,
Compress older history, History multiplier, Sample spacing). App and tray icon previews keep their track widths, readings and fade progress through language and theme changes in both Settings layouts. The graph preview uses up to 80 additional pixels of spare height while keeping the sampling interval visible. Preview tabs stay mounted as the graph changes. Rapid choices during fade-out keep the same 105 ms handoff and 210 ms finish. Returning to the visible graph reverses from the last frame. Open device choices survive changes to the animation rate and resizing between icons and text. Inspect the full sequence with the motion example using `--preview --animation`. **Processes**
(include TaskManager itself, per-core CPU statistics); **Updates**; **Global shortcut**
(Control-Shift-Escape with inline registration status and an explicit retry); **Window management** (Always on top, Hide on close).
TMOG's popout, skins, screensaver and remote-connection settings are out of scope.
Theme is one setting, App theme (Match System / Light / Dark), mapped straight onto
agg-gui's Light and Dark visuals; TMOG's Colors popover (display mode, VFD text,
saturation, bloom, HDR) is out of scope.

## 6. Crate layout (mirrors HDTreeMap)

```
taskmanager-core/     rlib, everything testable, no platform code
  src/fonts.rs          font sizes + Font Awesome code points (fa::*)
  src/theme.rs          ThemeChoice {System, Light, Dark}, agg-gui Visuals, ChannelPalette
  src/format.rs         bytes, rates, %, °C/°F, durations; sizes one decimal ("2.2 GB"),
                        rates three significant figures with "/sec" ("35.8 KB/sec")
  src/reading.rs        Reading<T>
  src/telemetry/        snapshot (Snapshot), machine (MachineInfo), history (ring +
                        compression), series (SeriesId, HistoryStore), producer
                        (SampleProducer), state (TelemetryState), sampler (both)
  src/process/          key (ProcessKey), table (rows, grouping, exited retention), tree,
                        kind (Application / Background heuristics)
  src/platform/mod.rs   TelemetryProvider + PlatformServices traits
  src/platform/demo/    demo platform: simulated machine, demo_platform(seed) (all targets)
  src/platform/parse/   pure parsers: proc_stat (/proc/<pid>/stat), procfs (stat, meminfo,
                        PSI, loadavg), sysfs (caches, link speed), desktop (.desktop),
                        net (interface kinds, networksetup), logical_processor (Windows
                        cache records); later launchctl, netstat tables, …
  src/state/recorder.rs replay clock and file jobs, with state/trace_index.rs for seeks
  src/settings.rs       persisted settings (JSON) + SettingsStore trait
  src/state/            AppState: current page, theme state (choice, OS appearance,
                        installed look), selection, sampler pump, notices
  src/ui/               mod.rs root (sidebar + page host + status bar), chrome/,
                        instruments/ (§3), pages/<one module per screen>
  tests/                headless UI tests per page, file_line_count, parsers
  examples/             screenshot_pages (render every page to PNG from the demo),
                        compare_refs (side-by-side with reference/ for review)
taskmanager-native/   bin `taskmanager`: agg-gui-shell + NativePlatform (platform/: mod.rs
                        provider + services, processes, devices, machine, rates, sysinfo
                        base + {macos,windows,linux,unix}.rs), CLI (cli.rs, dump.rs for
                        --dump-snapshot), persistence, menu bar
taskmanager-wasm/     cdylib: agg-gui-web-shell + DemoPlatform
demo/                 static canvas page + Bun/Vite build + Chromium smoke test
```

## 7. Testing and visual verification

- `cargo test --workspace`: unit tests for formatting, Reading/History (gaps,
  compression), process identity, grouping, every parser from fixtures, recorder
  round-trip; headless UI tests that build each page on `DemoPlatform`, drive input
  through agg-gui's test harness and assert on widget state.
- `file_line_count` test: every first-party text file ≤ 800 lines.
- **Screenshot harness**: `TASKMANAGER_SCREENSHOT=out.png TASKMANAGER_PAGE=summary
  cargo run -p taskmanager-native -- --demo` renders one frame and exits;
  `cargo run -p taskmanager-core --example screenshot_pages -- out/` renders every page
  (and every Performance device) headless at 2484 x 1582 from the seeded demo machine,
  Light and Dark.
- **Reference comparison**: `cargo run -p taskmanager-core --example compare_refs` writes
  `target/compare/<page>.png` (ours | reference, side by side) plus a coarse layout score
  (mean difference over a 32 x 20 grid of luminance and hue). Used by the implementer
  and reviewer at the end of each page step and in PR descriptions; it is not a CI gate
  because `reference/` is not in the repo.
- CI (Linux, macOS, Windows): fmt, clippy `-D warnings`, tests; wasm32 check.

## 8. Workflow

Orchestrator (main Claude session) splits each milestone into small steps; the
**implementer** subagent builds one step; the **reviewer** subagent reviews it against
this plan, CLAUDE.md and the reference image; the orchestrator fixes or re-delegates,
then commits. One commit per green step. `scripts/pre-commit-check.sh` before every
commit.

## 9. Milestones

| | Milestone | Done when |
|---|---|---|
| M0 | Scaffold | Workspace, CLAUDE.md, CI, pre-commit, launchers, file_line_count; window opens with sidebar, title row, empty pages, status bar; Light/Dark theme; screenshot env var works. |
| M1 | Telemetry core | Reading, Snapshot, Sampler, History with gaps + compression, ProcessKey; DemoPlatform; NativePlatform base on sysinfo for CPU, memory, processes, disks, network on all three OSes. |
| M2 | Instruments | SegmentBar, ColumnMeters, TraceGraph, MiniGraph, VfdText, MetricTile, StatGrid, UsageCell, with screenshot examples matching the references' look. |
| M3 | Summary | §5.1 matches `01-summary.png` in Light and the website's dark summary. |
| M4 | Performance | All devices of §5.2; per-OS extras for kernel time, memory composition, GPU, power, thermals. |
| M5 | Processes | §5.3 incl. grouping, tree, details pane, identity-safe End task / Force quit. |
| M6 | Inventories | System Info, Startup apps, Users, Services (§5.4–5.7) on all three OSes. |
| M7 | Hardware | Power & Freq, Processor (§5.8–5.9). |
| M8 | Network & drivers | Connections, Drivers (§5.11, 5.13). |
| M9 | Apps | Installed Apps (§5.12). |
| M10 | Benchmarks | Gauge widget + CPU/GPU/Disk/Internet kernels + score (§5.15). |
| M11 | Recorder | .tmtrace record/replay driving all pages (§5.10). |
| M12 | Settings & polish | Settings page (§5.16), global shortcut, tray/menu bar item, persistence, About. |
| M13 | Web demo & release | wasm demo on GitHub Pages; release workflow (macOS universal .app, Windows zip, Linux tar.gz/AppImage); README with hero. |

### Browser delivery

The interactive demo starts with 61 samples from the seeded machine at the default interval, including Flight Recorder charts and sensor ranges. The first
establishes rate baselines. Only simulation time advances during startup, so
animation and input still use the frame clock. Live native sampling starts cold.
The web build uses wasm-pack and Vite with relative asset URLs. CI serves the
production bundle under `/TaskManager/` and checks navigation, live updates and
Settings persistence in Chromium and Firefox. Firefox reloads during Settings navigation with the console check active across documents. The web shell checks for exceptions at the frame boundary so nested microtasks during a WebGL call cannot stop a live frame. A fresh profile follows prefers-reduced-motion live, including with blocked storage. Browser checks compare the live caption, restore a saved 30 fps override and switch back to Match System. They also cover service and startup selections across refresh, CPU load averages, queue and I/O counts and the GPU tiler preview. The README hero comes from this test.
The [public demo](https://larsbrubaker.github.io/TaskManager/) deploys from main after a manual CI run passes. Use `node smoke.mjs --published` from `demo/` to check the live site.
Physical device checks remain open. The production demo passed all destinations in Chrome and Playwright WebKit on macOS and Playwright Firefox under Xvfb on Ubuntu ARM, including reduced motion, a saved 30 fps override and double-density WebGL2 fallback.

## 10. Open questions

- Which privileged metrics are reachable without root/admin on each OS (macOS IOReport
  power and residency, Windows per-process GPU, Linux RAPL needs read access to
  `/sys/class/powercap`); unreachable ones are `Unavailable`, never faked.
- Global Control-Shift-Escape: on Windows it belongs to the system Task Manager; we offer
  it only where we can register it without replacing system behaviour.
