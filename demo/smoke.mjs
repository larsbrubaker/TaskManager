// Exercise a local production build or the published GitHub Pages demo.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium, firefox, webkit } from "playwright";
import { preview } from "vite";

const engine = process.env.BROWSER_ENGINE ?? "chromium";
const launcher = [chromium, webkit, firefox].find(browser => browser.name() === engine);
assert(launcher, "BROWSER_ENGINE must be chromium, webkit or firefox");
const output = engine === "chromium" ? "../target" : `../target/${engine}`;

const published = process.argv.includes("--published");
const server = published ? null : await preview({
  base: "/TaskManager/",
  preview: { host: "127.0.0.1", port: 0 },
});
const demoUrl = server ? server.resolvedUrls.local[0] : "https://larsbrubaker.github.io/TaskManager/";
console.log("Testing", demoUrl);
let browser;
try {
  const options = { headless: process.env.BROWSER_HEADED !== "1" };
  if (engine === "chromium") {
    options.channel = process.env.BROWSER_CHANNEL;
    options.args = ["--enable-unsafe-swiftshader"];
  }
  browser = await launcher.launch(options);
  console.log(`Testing ${engine} ${browser.version()}`);
  const saved = "taskmanager.settings.v1";
  const page = await browser.newPage({
    colorScheme: "dark",
    viewport: { width: 1242, height: 791 },
  });
  const errors = [];
  function watchErrors(tab) {
    tab.on("pageerror", error => {
      console.error(error);
      errors.push(error.message);
    });
    tab.on("console", msg => {
      if (msg.type() === "error") {
        console.error(msg.text());
        errors.push(msg.text());
      }
    });
  }
  watchErrors(page);
  const ready = () => page.waitForSelector("canvas[data-ready=true]");
  await page.goto(demoUrl);
  await ready();
  await page.screenshot({ path: `${output}/web-summary.png` });

  // No pointer movement. Only a scheduled sample should change this status strip.
  const status = () => page.screenshot({ clip: { x: 280, y: 757, width: 590, height: 32 } });
  const first = await status();
  await page.waitForTimeout(2400);
  assert(!first.equals(await status()), "The simulated machine stopped sampling");

  // Compare only the solid key. Neither the changing rates nor the graph
  // itself should turn a missed resource switch into a passing check.
  // Wait for the actual dark-panel palette color. A fixed delay can
  // catch a partially faded frame on a busy software renderer.
  async function waitForKey(name, rgb, clip = { x: 378, y: 125, width: 13, height: 10 }) {
    const deadline = Date.now() + 3000;
    do {
      const key = await page.screenshot({ clip });
      const matches = await page.evaluate(async ([png, expected, strip]) => {
        const img = new Image();
        img.src = "data:image/png;base64," + png;
        await img.decode();
        const ctx = new OffscreenCanvas(img.width, img.height).getContext("2d");
        ctx.drawImage(img, 0, 0);
        const data = ctx.getImageData(strip ? 0 : 6, 0, strip ? img.width : 1, img.height).data;
        return data.some((_, i) => i % 4 === 0 &&
          expected.every((value, j) => Math.abs(data[i + j] - value) <= 2));
      }, [key.toString("base64"), rgb, name === "scheduler"]);
      if (matches) return key;
      await page.waitForTimeout(70);
    } while (Date.now() < deadline);
    await page.screenshot({ path: `${output}/web-preview-${name}.png` });
    assert.fail(`Missing ${name} preview`);
  }

  // Verify every destination actually paints a different title. Restrict
  // comparisons to the heading so live graphs cannot mask a missed click.
  const title = () => page.screenshot({ clip: { x: 290, y: 6, width: 285, height: 42 } });
  const titles = new Set([(await title()).toString("base64")]);
  for (const [i, y] of [65, 101, 138, 174, 210, 247, 307, 343, 380,
                        416, 452, 489, 525, 561, 773].entries()) {
    await page.mouse.click(65, y);
    await page.waitForTimeout(400);
    if (y === 65) {
      const heading = () => page.screenshot({clip: {x: 490, y: 75, width: 220, height: 42}});
      const cpu = await heading();
      // The first stat label stays fixed below the queue and load plots, and both CPU grids.
      const stat = () => page.screenshot({clip: {x: 498, y: 593, width: 92, height: 17}});
      await page.screenshot({path: `${output}/web-cpu-initial.png`});
      const baseline = await stat();
      const tabs = () => page.screenshot({clip: {x: 975, y: 156, width: 232, height: 30}});
      const logical = await tabs();
      const modes = new Set([logical.toString("base64")]);
      for (const [name, x] of [["classes", 1075], ["overall", 1003], ["logical", 1160]]) {
        await page.mouse.click(x, 170);
        await page.mouse.move(482, 65);
        assert(cpu.equals(await heading()), "CPU heading flashed on " + name);
        await page.waitForFunction(([key, expected]) =>
          JSON.parse(localStorage.getItem(key))?.cpu_view?.toLowerCase() === expected,
          [saved, name], {timeout: 5000});
        // Software rendering can present an older frame after the click.
        // Require a distinct selection and a stable underline on two draws.
        const deadline = Date.now() + 5000;
        let prior = null;
        for (;;) {
          await page.waitForTimeout(120);
          const current = await tabs();
          const arrived = name === "logical"
            ? logical.equals(current) : !modes.has(current.toString("base64"));
          if (arrived && prior && current.equals(prior)) break;
          assert(Date.now() < deadline, "CPU selector did not settle on " + name);
          prior = current;
        }
        await page.screenshot({path: `${output}/web-cpu-${name}.png`});
        assert(baseline.equals(await stat()), "CPU statistics moved on " + name);
        const selected = await tabs();
        if (name === "logical") assert(logical.equals(selected), "CPU selector did not return");
        else modes.add(selected.toString("base64"));
      }
      assert.equal(modes.size, 3, "CPU view did not change");
      await page.mouse.click(326, 187); // Performance → Memory
      await page.waitForTimeout(400);
      assert(!cpu.equals(await heading()), "Memory did not open");
      // The tooltip extends into the empty history left of the newest sample.
      const readout = () => page.screenshot({clip: {x: 1080, y: 427, width: 105, height: 52}});
      const faultReadout = () => page.screenshot({clip: {x: 1080, y: 560, width: 105, height: 52}});
      const faults = await faultReadout();
      const plain = await readout();
      // Probe a complete sample inside the plot, away from the moving right edge.
      await page.mouse.move(1198, 450);
      const deadline = Date.now() + 2000;
      // Both linked readouts must appear. An animated graph alone can
      // change the first crop before Firefox presents the cursor frame.
      for (;;) {
        const [compressor, counts] = await Promise.all([readout(), faultReadout()]);
        if (!plain.equals(compressor) && !faults.equals(counts)) break;
        assert(Date.now() < deadline, "Compressor and fault counts did not follow the same cursor");
        await page.waitForTimeout(50);
      }
      await page.screenshot({path: `${output}/web-paging.png`});
      assert(!plain.equals(await readout()), "Missing compressor history readout");
      assert(!faults.equals(await faultReadout()), "Fault counts did not follow the compressor cursor");

      const memory = await heading();
      await page.mouse.click(326, 436); // Performance → physical drive
      await page.waitForTimeout(400);
      assert(!memory.equals(await heading()), "Drive did not open");
      const diskReadouts = () => Promise.all([265, 393, 520].map(y =>
        page.screenshot({clip: {x: 1085, y, width: 80, height: 36}})));
      const idle = await diskReadouts();
      await page.mouse.move(1180, 410);
      const until = Date.now() + 2000;
      for (;;) {
        const linked = await diskReadouts();
        if (linked.every((shot, i) => !shot.equals(idle[i]))) break;
        assert(Date.now() < until, "Disk throughput, operations and latency did not follow the same cursor");
        await page.waitForTimeout(50);
      }
      await page.screenshot({path: `${output}/web-iops.png`});

      const drive = await heading();
      await page.mouse.click(326, 270); // Performance → GPU
      await page.waitForTimeout(400);
      assert(!drive.equals(await heading()), "GPU did not open");
      const engine = () => page.screenshot({clip: {x: 725, y: 435, width: 85, height: 40}});
      const resting = await engine();
      await page.mouse.move(1198, 280);
      const gpuDeadline = Date.now() + 2000;
      while (resting.equals(await engine())) {
        assert(Date.now() < gpuDeadline, "GPU engine did not follow the memory cursor");
        await page.waitForTimeout(50);
      }
      await page.screenshot({path: `${output}/web-gpu.png`});
      const gpu = await heading();
      await page.mouse.click(326, 355); // Performance → NPU
      await page.waitForTimeout(400);
      const neural = await heading();
      assert(!gpu.equals(neural), "NPU did not open");
      // Check the cursor lines well above the baseline in both plots.
      const neuralPlots = () => Promise.all([250, 502].map(y =>
        page.screenshot({clip: {x: 1170, y, width: 48, height: 35}})));
      const unlinked = await neuralPlots();
      await page.mouse.move(1198, 548);
      const neuralDeadline = Date.now() + 2000;
      for (;;) {
        const linked = await neuralPlots();
        if (linked.every((shot, i) => !shot.equals(unlinked[i]))) break;
        assert(Date.now() < neuralDeadline, "NPU activity and watts did not follow the same cursor");
        await page.waitForTimeout(50);
      }
      await page.screenshot({path: `${output}/web-npu.png`});
      const hold = async (x, y) => {
        await page.mouse.move(x, y);
        await page.mouse.down();
        await page.waitForTimeout(1200);
        await page.mouse.up();
      };
      await hold(326, 526); // Performance → Energy across a live sample
      await waitForKey("energy", [255, 208, 60], {x: 505, y: 149, width: 13, height: 10});
      assert(!neural.equals(await heading()), "Energy did not open");
      const metric = () => page.screenshot({clip: { x: 502, y: 411, width: 222, height: 22 }});
      const demand = await metric();
      await hold(1168, 422);
      await page.waitForTimeout(550);
      await page.mouse.move(1070, 236);
      await page.waitForTimeout(200);
      await page.screenshot({path: `${output}/web-wakeups.png`});
      assert(!demand.equals(await metric()), "Interrupt wakeups did not open");

      const energy = await heading();
      await page.mouse.click(326, 610); // Performance → Wi-Fi
      await page.waitForTimeout(450);
      assert(!energy.equals(await heading()), "Wi-Fi did not open");
      // Inspect the vertical cursor in the quiet part of the seeded
      // history, away from both the burst and the changing right edge.
      const networkReadouts = () => Promise.all([222, 362].map(y =>
        page.screenshot({clip: {x: 745, y, width: 30, height: 33}})));
      const traffic = await networkReadouts();
      await page.mouse.move(760, 386);
      const limit = Date.now() + 3000;
      for (;;) {
        const linked = await networkReadouts();
        if (linked.every((shot, i) => !shot.equals(traffic[i]))) break;
        assert(Date.now() < limit, "Throughput and packet rates did not follow the same cursor");
        await page.waitForTimeout(50);
      }
      await page.screenshot({path: `${output}/web-packets.png`});
    }
    if (y === 101) {
      await page.screenshot({ path: `${output}/web-processes.png` });
      const rankHeading = () => page.screenshot({ clip: { x: 265, y: 598, width: 166, height: 19 } });
      const heading = await rankHeading();
      const cpuKey = {x: 264, y: 603, width: 13, height: 10};
      await waitForKey("cpu-ranking", [90, 220, 100], cpuKey);
      await page.mouse.click(686, 608);
      await waitForKey("switch-ranking", [76, 188, 240], cpuKey);
      await page.screenshot({path: `${output}/web-switches.png`});
      const ranking = {x: 757, y: 603, width: 13, height: 10};
      await waitForKey("memory-ranking", [224, 106, 242], ranking);
      await page.mouse.click(1180, 608);
      await waitForKey("fault-ranking", [255, 160, 76], ranking);
      await waitForKey("switch-ranking", [76, 188, 240], cpuKey);
      await page.mouse.click(696, 608);
      await waitForKey("cpu-ranking", [90, 220, 100], cpuKey);
      await page.screenshot({path: `${output}/web-faults.png`});
      await page.mouse.click(1180, 608);
      await waitForKey("memory-ranking", [224, 106, 242], ranking);
      await page.mouse.click(850, 640); // First memory result
      await page.waitForTimeout(250);
      assert(!heading.equals(await rankHeading()), "Memory ranking did not open details");
      // Compare the popup with the same region after dismissal, above
      // the moving CPU and memory bars and away from the selected row.
      const menu = () => page.screenshot({ clip: { x: 385, y: 189, width: 165, height: 83 } });
      await page.mouse.click(380, 160, { button: "right" });
      await page.waitForTimeout(250);
      const opened = await menu();
      await page.screenshot({ path: `${output}/web-process-menu.png` });
      await page.keyboard.press("Escape");
      await page.waitForTimeout(200);
      assert(!opened.equals(await menu()), "Process menu did not open and dismiss");
      // The selected process title travels with the expanding properties panel.
      const processTitle = y => page.screenshot({clip: {x: 292, y, width: 150, height: 23}});
      const selectedTitle = await processTitle(599);
      for (const [buttonY, titleY] of [[611, 455], [467, 599]]) {
        await page.mouse.click(925, buttonY);
        await page.mouse.move(40, 22);
        const end = Date.now() + 3000;
        while (!selectedTitle.equals(await processTitle(titleY))) {
          assert(Date.now() < end, "Properties did not settle with the selected process");
          await page.waitForTimeout(50);
        }
        if (buttonY === 611) {
          await page.screenshot({path: `${output}/web-process-properties.png`});
        }
      }
    }
    if (y === 138) {
      await page.mouse.click(1188, 26); // Reload machine details
      await page.waitForTimeout(250);
      await page.screenshot({ path: `${output}/web-system.png` });
      const exportOptions = () => page.screenshot({clip: {x: 1095, y: 119, width: 92, height: 31}});
      const closed = await exportOptions();
      for (const [ext, item] of [["txt", 119], ["json", 141]]) {
        await page.mouse.click(1140, 96);
        // Wait for the popup to finish opening before selecting an item.
        let previous = closed;
        const deadline = Date.now() + 4000;
        for (;;) {
          await page.waitForTimeout(90);
          const options = await exportOptions();
          if (!options.equals(closed) && options.equals(previous)) break;
          assert(Date.now() < deadline, "Export menu did not settle for " + ext);
          previous = options;
        }
        const download = page.waitForEvent("download", { timeout: 5000 });
        await page.mouse.click(1140, item);
        const file = await download;
        assert.equal(file.suggestedFilename(), `SystemInfo.${ext}`);
        const report = await readFile(await file.path(), "utf8");
        assert(report.includes("2.4 MB  ·  Super  4 × 320.0 KB · Efficiency  6 × 192.0 KB"), "Incomplete L1 breakdown");
        assert(report.includes("22.0 MB  ·  Super  1 × 16.0 MB · Efficiency  1 × 6.0 MB"), "Incomplete L2 breakdown");
        if (ext === "txt") {
          assert.match(report, /Computer name\tdemo-macbook/);
          // The download can arrive while the popup is still dismissing.
          await page.mouse.move(1188, 26);
          const closeDeadline = Date.now() + 4000;
          while (!closed.equals(await exportOptions())) {
            assert(Date.now() < closeDeadline, "Export menu did not close after TXT");
            await page.waitForTimeout(50);
          }
        } else {
          const sections = JSON.parse(report);
          assert.deepEqual(sections[0].items[0], ["Computer name", "demo-macbook"]);
          assert(sections.some(section => section.title === "Network"));
        }
      }
    }
    if (y === 174 || y === 247) {
      const category = () => page.screenshot({clip: {x: 1010, y: 78, width: 110, height: 18}});
      const rows = () => page.screenshot({clip: {x: 425, y: 248, width: 188, height: 88}});
      const all = await category();
      const before = await rows();
      await page.mouse.click(y === 174 ? 780 : 1040, 148);
      await page.waitForTimeout(400);
      assert(!all.equals(await category()), "Count card did not update category");
      assert(!before.equals(await rows()), "Count card did not filter visible rows");
      await page.screenshot({path: y === 174 ? `${output}/web-startup-filter.png` : `${output}/web-service-filter.png`});
      await page.mouse.click(325, 150);
      await page.waitForTimeout(400);
      assert(all.equals(await category()) && before.equals(await rows()), "Inventory card did not restore all rows");

      // Compare just the selection title. A live PID or changing status
      // strip must not mask a dropped selection on refresh.
      const detail = () => page.screenshot({clip: {x: 265, y: 674, width: 200, height: 22}});
      const selectRow = async row => {
        await page.mouse.click(430, 261 + row * 31);
        await page.mouse.move(390, 50);
        await page.waitForTimeout(400);
        return detail();
      };
      const prompt = await detail();
      const firstJob = await selectRow(0);
      const lastJob = await selectRow(2);
      assert.equal(new Set([prompt, firstJob, lastJob].map(image => image.toString("base64"))).size, 3,
        "Inventory details did not follow the selected row");
      await page.mouse.click(1195, 85);
      await page.waitForTimeout(400);
      assert(lastJob.equals(await detail()), "Refresh lost the selected job");
      assert(firstJob.equals(await selectRow(0)), "Could not return to the first job");
    }
    if (y === 561) {
      // Restrict the completion check to the score digits. Button states
      // and in-progress dial updates can change before the suite finishes.
      const score = () => page.screenshot({clip: {x: 266, y: 671, width: 146, height: 24}});
      const dial = x => page.screenshot({clip: {x, y: 371, width: 92, height: 24}});
      const empty = await score();
      const idle = await Promise.all([dial(603), dial(987)]);
      await page.mouse.click(341, 717);
      await page.mouse.move(90, 28);
      const deadline = Date.now() + 30000;
      while (empty.equals(await score())) {
        assert(Date.now() < deadline, "Portable benchmark suite did not report a score");
        await page.waitForTimeout(150);
      }
      await page.waitForTimeout(600);
      assert(!idle[0].equals(await dial(603)), "Average dial stayed blank");
      assert(!idle[1].equals(await dial(987)), "Peak dial stayed blank");
      await page.screenshot({path: `${output}/web-benchmarks.png`});
    }
    titles.add((await title()).toString("base64"));
    assert.equal(titles.size, i + 2, `Destination at y=${y} did not paint a new title`);
  }
  // Settings
  await page.waitForTimeout(450);
  await page.screenshot({ path: `${output}/web-settings.png` });
  await page.mouse.click(1085, 570); // Smooth curves
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.smooth === false, saved);
  await page.mouse.click(590, 74); // Graphs
  await page.waitForTimeout(480);
  await waitForKey("cpu", [90, 220, 100]);
  // Compare the static picker caption, excluding the live values in the legend.
  const previewName = () => page.screenshot({ clip: { x: 475, y: 256, width: 155, height: 14 } });
  // Every CPU source has the same green key. Check the static part of
  // the legend as well, so we cannot capture the previous plot mid-fade.
  const legendPrefix = () => page.screenshot({ clip: { x: 397, y: 120, width: 24, height: 19 } });
  const overallPrefix = await legendPrefix();
  async function selectCpu(steps, name) {
    await page.mouse.click(620, 263);
    for (let i = 0; i < Math.abs(steps); ++i) {
      await page.keyboard.press(steps > 0 ? "ArrowDown" : "ArrowUp");
    }
    await page.keyboard.press("Enter");
    await page.mouse.move(1060, 182);
    await page.waitForTimeout(300);
    const deadline = Date.now() + 3000;
    do {
      await page.waitForTimeout(60);
      await waitForKey(name, [90, 220, 100]);
      if (overallPrefix.equals(await legendPrefix()) === (name !== "class")) break;
      assert(Date.now() < deadline, `CPU legend did not switch to ${name}`);
    } while (true);
    await page.screenshot({ path: `${output}/web-preview-${name}.png` });
    return previewName();
  }
  const overallCpu = await previewName();
  const cpuClass = await selectCpu(1, "class");
  const cpuCore = await selectCpu(2, "core");
  assert(!overallCpu.equals(cpuClass), "CPU class selection stayed on Overall");
  assert(!cpuClass.equals(cpuCore) && !overallCpu.equals(cpuCore), "Logical CPU did not appear");
  await page.mouse.click(620, 263);
  for (let i = 0; i < 10; i++) await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(810, 172);
  await waitForKey("load-average", [76, 188, 240]);
  await page.screenshot({path: `${output}/web-settings-load.png`});
  const loadCaption = await previewName();
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(810, 172);
  // Load and queue share the same blue key. The orange I/O key moves
  // horizontally with the number of digits in the live queue reading.
  await waitForKey("scheduler", [255, 160, 76], { x: 470, y: 125, width: 42, height: 10 });
  assert(!loadCaption.equals(await previewName()), "CPU scheduler did not replace load");
  await page.screenshot({path: `${output}/web-settings-demand.png`});
  assert(overallCpu.equals(await selectCpu(-14, "overall")), "Could not restore Overall CPU");
  // A 240 px sidebar shift moves the centred graph by half that distance.
  // Wait for the actual endpoint before trying to hit the moving button.
  const settingsHeading = x => page.screenshot({ clip: { x, y: 6, width: 165, height: 42 } });
  const settingsTitle = await settingsHeading(290);
  async function waitForSettingsTitle(x) {
    const deadline = Date.now() + 3000;
    do {
      if (settingsTitle.equals(await settingsHeading(x))) return;
      await page.waitForTimeout(40);
    } while (Date.now() < deadline);
    assert.fail(`Settings title did not settle at x=${x}`);
  }
  await page.mouse.click(267, 26);
  await page.mouse.move(1190, 35);
  await waitForSettingsTitle(50);
  await waitForKey("expanded-cpu", [90, 220, 100], { x: 258, y: 125, width: 13, height: 10 });
  await page.screenshot({ path: `${output}/web-settings-expanded.png` });
  await page.mouse.click(27, 26);
  await page.mouse.move(1190, 35);
  await waitForSettingsTitle(290);
  await waitForKey("restored-cpu", [90, 220, 100]);
  await page.mouse.click(738, 263); // GPU
  await waitForKey("gpu", [79, 166, 255]);
  await page.mouse.move(1070, 182);
  await page.waitForTimeout(200);
  await page.screenshot({path: `${output}/web-settings-gpu.png`});
  // Check the engine key on the second graph. The GPU key stays
  // blue through every engine choice, including the memory overview.
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(1070, 182);
  await waitForKey("tiler", [255, 122, 69], {x: 746, y: 125, width: 13, height: 10});
  await page.screenshot({path: `${output}/web-settings-tiler.png`});
  await page.mouse.click(787, 263); // NPU
  await waitForKey("npu", [255, 122, 69]);
  await page.mouse.move(870, 185);
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${output}/web-settings-npu.png` });
  await page.mouse.click(844, 263); // Memory
  await waitForKey("memory", [224, 106, 242]);
  await page.mouse.move(1065, 180);
  await page.waitForTimeout(250);
  await page.screenshot({ path: `${output}/web-memory-inspection.png` });
  // Memory size and page backing use magenta. Check the static legend
  // prefix before continuing with the activity charts.
  const usageLegend = await legendPrefix();
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowDown"); // Compressor
  await page.keyboard.press("ArrowDown"); // Page backing
  await page.keyboard.press("Enter");
  await page.mouse.move(860, 180);
  const backingDeadline = Date.now() + 3000;
  do {
    await page.waitForTimeout(80);
    await waitForKey("backing", [224, 106, 242]);
    if (!usageLegend.equals(await legendPrefix())) break;
    assert(Date.now() < backingDeadline, "Page backing did not replace memory usage");
  } while (true);
  await page.screenshot({ path: `${output}/web-preview-backing.png` });
  for (const name of ["page-lists", "cache", "free-pages"]) {
    const previous = await legendPrefix();
    await page.mouse.click(620, 263);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await page.mouse.move(860, 180);
    const deadline = Date.now() + 3000;
    do {
      await page.waitForTimeout(80);
      await waitForKey(name, [224, 106, 242]);
      if (!previous.equals(await legendPrefix())) break;
      assert(Date.now() < deadline, name + " did not replace the previous memory preview");
    } while (true);
    await page.screenshot({ path: `${output}/web-preview-${name}.png` });
  }
  // Composition has a two-row legend. Check both app memory and the
  // compressed RAM key on the lower row before moving on to page counts.
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(860, 180);
  await waitForKey("composition", [224, 106, 242], { x: 378, y: 118, width: 13, height: 10 });
  await waitForKey("compressed", [255, 208, 60], { x: 378, y: 214, width: 13, height: 10 });
  await page.screenshot({ path: `${output}/web-preview-composition.png` });
  // Page counts have their own scales and legend colors.
  for (const [name, color] of [
    ["swap", [76, 188, 240]],
    ["compression", [224, 106, 242]],
    ["page-io", [60, 207, 174]],
    ["faults", [90, 220, 100]],
    ["reuse", [76, 188, 240]],
  ]) {
    await page.mouse.click(620, 263);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await page.mouse.move(860, 180);
    await waitForKey(name, color);
    await page.screenshot({ path: `${output}/web-preview-${name}.png` });
  }
  await page.mouse.click(903, 263); // Disk
  await waitForKey("disk", [60, 207, 174]);
  // The timing view splits the preview into three equal plots. Check
  // all three keys so a missing counter cannot pass as a layout change.
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(920, 180);
  await waitForKey("disk-response", [76, 188, 240], {x: 623, y: 118, width: 13, height: 10});
  await waitForKey("disk-in-flight", [224, 106, 242], {x: 869, y: 118, width: 13, height: 10});
  await waitForKey("disk-activity", [60, 207, 174], {x: 378, y: 118, width: 13, height: 10});
  await page.screenshot({ path: `${output}/web-settings-disk.png` });
  // Read and write latency share a scale. Queue depth has its own scale.
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(920, 180);
  await waitForKey("disk-write-latency", [255, 160, 76], {x: 623, y: 118, width: 13, height: 10});
  await waitForKey("disk-read-latency", [60, 207, 174], {x: 378, y: 118, width: 13, height: 10});
  await waitForKey("disk-queue", [224, 106, 242], {x: 869, y: 118, width: 13, height: 10});
  await page.screenshot({ path: `${output}/web-settings-latency.png` });
  await page.mouse.click(1021, 263); // Energy
  await waitForKey("energy", [255, 208, 60]);
  await page.mouse.click(1083, 263); // Thermals
  await waitForKey("thermals", [255, 160, 76]);
  await page.mouse.move(820, 180);
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${output}/web-settings-thermals.png` });
  await page.mouse.click(967, 263); // Network
  await waitForKey("network", [76, 188, 240]);
  await page.mouse.move(1080, 183);
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${output}/web-settings-network.png` });
  // The device menu stays open while the simulated machine samples.
  await page.mouse.move(310, 225);
  await page.waitForTimeout(300);
  const primary = await previewName();
  await page.mouse.click(620, 263);
  await page.waitForTimeout(1150);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.mouse.move(310, 225);
  await page.waitForTimeout(400);
  assert(!primary.equals(await previewName()), "Adapter selection lost during live sampling");
  await page.screenshot({ path: `${output}/web-adapter.png` });
  await page.mouse.click(620, 263);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await page.mouse.move(310, 225);
  await page.waitForTimeout(400);
  assert(primary.equals(await previewName()), "Could not restore primary adapter");
  await page.mouse.click(175, 773); // Light mode
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.theme === "light", saved);
  // After switching themes the Graphs card should still be in place.
  await page.waitForTimeout(350);
  await page.screenshot({ path: `${output}/web-graphs.png` });
  await waitForKey("network", [76, 188, 240]);
  const changeInterval = async (arrow, expected) => {
    await page.mouse.click(1030, 590);
    await page.keyboard.press(arrow);
    await page.keyboard.press("Enter");
    await page.waitForFunction(([key, value]) =>
      JSON.parse(localStorage.getItem(key))?.interval === value, [saved, expected]);
  };
  await changeInterval("ArrowUp", "Half");
  await page.screenshot({ path: `${output}/web-sampling.png` });
  await page.mouse.click(1085, 452); // Dashed secondary lines
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.dashed === true, saved);
  await page.reload();
  await ready();
  assert.equal(await page.evaluate(() => document.documentElement.classList.contains("dark")), false);
  assert.equal(await page.evaluate(key => JSON.parse(localStorage.getItem(key)).smooth, saved), false);
  await page.screenshot({ path: `${output}/web-light.png` });
  await waitForKey("restored-network", [76, 188, 240]);
  // Reload goes straight to Graphs. Return to Appearance to toggle curves.
  await page.mouse.click(440, 74);
  await page.waitForTimeout(450);
  await page.mouse.click(1085, 570);
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.smooth === true, saved);
  await page.mouse.click(590, 74);
  await page.waitForTimeout(480);
  await changeInterval("ArrowDown", "One");
  await page.mouse.click(1085, 452);
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.dashed === false, saved);
  await page.mouse.click(175, 773);
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key))?.theme === "dark", saved);
  assert.deepEqual(errors, []);

  // Firefox may drain microtasks inside a WebGL call on reload. Keep
  // listening across documents so a fresh canvas cannot hide a failed
  // frame in the departing one. Leave Settings at different points in
  // its scroll animation and verify the saved preferences each time.
  if (engine === "firefox") {
    const preferences = await page.evaluate(key => localStorage.getItem(key), saved);
    for (const frames of [0, 1, 3, 5]) {
      await page.reload();
      await ready();
      assert.equal(await page.evaluate(key => localStorage.getItem(key), saved), preferences);
      assert.deepEqual(errors, []);
      await page.mouse.click(440, 74);
      await page.waitForTimeout(300);
      await page.mouse.click(590, 74);
      await page.waitForFunction(key => JSON.parse(localStorage.getItem(key)).settings_page.section === "Graphs", saved);
      await page.evaluate(async count => {
        for (let i = 0; i < count; i++) await new Promise(requestAnimationFrame);
      }, frames);
    }
    await page.reload();
    await ready();
    assert.equal(await page.evaluate(key => localStorage.getItem(key), saved), preferences);
    assert.deepEqual(errors, []);
  }

  // Open the floating panel over Summary on a fresh launch. Its retained
  // layer must refresh the preview on new samples even with motion off.
  await page.evaluate(key => {
    const prefs = JSON.parse(localStorage.getItem(key));
    prefs.page = "summary";
    prefs.floating_settings = true;
    prefs.follow_system_motion = false;
    prefs.motion = "Off";
    localStorage.setItem(key, JSON.stringify(prefs));
  }, saved);
  await page.reload();
  await ready();
  const summaryTitle = await title();
  const panelTitle = () => page.screenshot({ clip: { x: 280, y: 158, width: 170, height: 22 } });
  const original = await panelTitle();
  await page.mouse.click(65, 773);
  await page.waitForTimeout(450);
  await page.screenshot({ path: `${output}/web-floating.png` });
  assert(summaryTitle.equals(await title()), "Floating settings replaced Summary");
  const opened = await panelTitle();
  assert(!original.equals(opened), "Settings did not open");
  const previewGraph = () => page.screenshot({ clip: { x: 330, y: 540, width: 640, height: 57 } });
  const previous = await previewGraph();
  await page.waitForTimeout(2200);
  assert(opened.equals(await panelTitle()), "Settings moved during sampling");
  assert(!previous.equals(await previewGraph()), "Floating preview stopped sampling");
  await page.mouse.click(65, 773);
  await page.waitForTimeout(400);
  assert(!opened.equals(await panelTitle()), "Floating settings failed to close");
  assert(summaryTitle.equals(await title()), "Dismissal changed the active page");
  assert.deepEqual(errors, []);

  // Record at least two samples. Compare the current sample count in the
  // footer, away from the time, animated charts and button hover states.
  await page.mouse.click(65, 380);
  await page.waitForTimeout(400);
  await page.mouse.click(1205, 81);
  await page.waitForTimeout(2300);
  await page.mouse.click(1205, 81);
  await page.waitForTimeout(350);
  const sample = () => page.screenshot({ clip: { x: 265, y: 760, width: 190, height: 24 } });
  const end = await sample();
  await page.mouse.click(328, 81); // Previous sample
  await page.waitForTimeout(200);
  assert(!end.equals(await sample()), "Replay did not step back");
  await page.mouse.click(442, 81); // Next sample
  await page.waitForTimeout(200);
  assert(end.equals(await sample()), "Replay did not return to the same sample");
  await page.screenshot({ path: `${output}/web-replay.png` });
  // The eased CPU axis spans x=307..724. Pick the second newest of 60 points.
  const previousX = 307 + Math.round(417 * (6 ** (58 / 59) - 1) / 5);
  await page.mouse.move(previousX, 220);
  await page.waitForTimeout(180);
  assert(end.equals(await sample()), "Hover changed replay position");
  await page.screenshot({ path: `${output}/web-correlate.png` });
  await page.mouse.click(previousX, 220);
  await page.waitForTimeout(200);
  assert(!end.equals(await sample()), "Chart click did not seek");
  await page.mouse.click(442, 81);
  await page.waitForTimeout(200);
  assert(end.equals(await sample()), "Chart did not select the preceding sample");
  assert.deepEqual(errors, []);

  // A new visitor's system preference initializes motion without saving
  // anything. A deliberate choice in Settings must then survive reload.
  const reduced = await browser.newPage({
    viewport: { width: 1242, height: 791 },
    reducedMotion: "reduce",
  });
  watchErrors(reduced);
  await reduced.goto(demoUrl);
  const openAppearance = async () => {
    await reduced.waitForSelector("canvas[data-ready=true]");
    await reduced.mouse.click(65, 773);
    await reduced.waitForTimeout(450);
  };
  await reduced.waitForSelector("canvas[data-ready=true]");
  assert.equal(await reduced.evaluate(key => localStorage.getItem(key), saved), null);
  await openAppearance();
  const changeCurves = async (smooth, motion) => {
    await reduced.mouse.click(1085, 570);
    await reduced.waitForFunction(([key, value]) =>
      JSON.parse(localStorage.getItem(key))?.smooth === value, [saved, smooth]);
    assert.equal(await reduced.evaluate(key => JSON.parse(localStorage.getItem(key)).motion, saved), motion);
  };
  await changeCurves(false, "Off");
  await reduced.screenshot({ path: `${output}/web-reduced.png` });
  const savedPrefs = () => reduced.evaluate(key => JSON.parse(localStorage.getItem(key)), saved);
  assert.equal((await savedPrefs()).follow_system_motion, true);
  // The caption is outside the animated graph. Require a live repaint
  // without another click, even when animation was disabled at startup.
  const motionHint = () => reduced.screenshot({clip: {x: 379, y: 318, width: 355, height: 15}});
  const offHint = await motionHint();
  const waitForReduced = async expected => {
    const deadline = Date.now() + 4000;
    while (offHint.equals(await motionHint()) !== expected) {
      assert(Date.now() < deadline, "Animation rate caption did not follow reduced motion");
      await reduced.waitForTimeout(60);
    }
  };
  await reduced.emulateMedia({ reducedMotion: "no-preference" });
  await waitForReduced(false);
  assert.equal((await savedPrefs()).motion, "Off", "System changes wrote to storage");
  await changeCurves(true, "Fps60");
  await reduced.emulateMedia({ reducedMotion: "reduce" });
  await waitForReduced(true);
  await changeCurves(false, "Off");
  await reduced.mouse.click(1010, 314);
  await reduced.keyboard.press("ArrowDown");
  await reduced.keyboard.press("ArrowDown");
  await reduced.keyboard.press("Enter");
  await reduced.waitForFunction(key => JSON.parse(localStorage.getItem(key)).motion === "Fps30", saved);
  await reduced.reload();
  await openAppearance();
  await changeCurves(true, "Fps30");
  assert.equal((await savedPrefs()).follow_system_motion, false);
  await reduced.emulateMedia({ reducedMotion: "no-preference" });
  await reduced.waitForTimeout(350);
  await changeCurves(false, "Fps30");
  await reduced.mouse.click(1010, 314);
  await reduced.keyboard.press("ArrowUp");
  await reduced.keyboard.press("ArrowUp");
  await reduced.keyboard.press("Enter");
  await reduced.waitForFunction(key => JSON.parse(localStorage.getItem(key)).follow_system_motion, saved);
  assert.equal((await savedPrefs()).motion, "Fps60");
  await reduced.close();
  assert.deepEqual(errors, []);

  // Private browsing can deny storage. Exercise this path together with
  // WebGL2 fallback and a high-density canvas at the minimum desktop size.
  const fallback = await browser.newPage({
    viewport: { width: 1100, height: 700 },
    reducedMotion: "reduce",
    deviceScaleFactor: 2,
  });
  watchErrors(fallback);
  await fallback.addInitScript(() => {
    Object.defineProperty(navigator, "gpu", { value: undefined });
    Object.defineProperty(window, "localStorage", {
      get() { throw new DOMException("Storage disabled", "SecurityError"); },
    });
  });
  await fallback.goto(demoUrl);
  await fallback.waitForSelector("canvas[data-ready=true]");
  assert.deepEqual(await fallback.locator("canvas").evaluate(c => [c.width, c.height]), [2200, 1400]);
  await fallback.mouse.click(60, 682);
  await fallback.waitForTimeout(450);
  await fallback.screenshot({ path: `${output}/web-fallback.png` });
  assert.deepEqual(errors, []);
  console.log("All pages, system exports, sampling, replay stepping, preference reload, reduced motion and high-DPI WebGL2 fallback passed.");
} finally {
  await browser?.close();
  await server?.close();
}
