// Check both Memory readouts in one presented frame. Changing legends and
// scrolling traces can change a screenshot even when neither tooltip is open.
import assert from "node:assert/strict";

export async function checkMemoryCursor(page, output, status) {
  async function linked() {
    const shot = await page.screenshot({ clip: { x: 1030, y: 485, width: 175, height: 205 } });
    return page.evaluate(async png => {
      const img = new Image();
      img.src = "data:image/png;base64," + png;
      await img.decode();
      const ctx = new OffscreenCanvas(img.width, img.height).getContext("2d");
      ctx.drawImage(img, 0, 0);
      const { data, width } = ctx.getImageData(0, 0, img.width, img.height);
      // The two plots have identical time axes. Look for the same pale
      // vertical hairline and the top border of each readout to its left.
      const light = (x, y) => {
        const i = (y * width + x) * 4;
        return Math.min(data[i], data[i + 1], data[i + 2]) > 70;
      };
      const tops = [0, 133];
      for (const top of tops) {
        let border = false;
        for (let y = top + 5; y < top + 22; ++y) {
          let bright = 0;
          for (let x = 10; x < 155; ++x) bright += light(x, y);
          if (bright > 45) border = true;
        }
        if (!border) return false;
      }
      // The fixed readout edges are near x=157 in this crop. Exclude
      // them so two aligned tooltips cannot stand in for a missing cursor.
      for (let x = 161; x < width; ++x) {
        let shared = 0;
        for (let y = 4; y < 68; ++y) {
          if (tops.every(top => light(x, top + y))) ++shared;
        }
        if (shared > 30) return true;
      }
      return false;
    }, shot.toString("base64"));
  }

  assert(!await linked(), "Unexpected Memory cursor before hover");
  for (const y of [520, 653]) {
    await page.mouse.move(1198, y);
    const deadline = Date.now() + 3000;
    while (!await linked()) {
      assert(Date.now() < deadline, "Missing linked Memory readouts at y=" + y);
      await page.waitForTimeout(50);
    }
    const before = await status();
    await page.waitForTimeout(1200);
    assert(!before.equals(await status()), "Sampling stopped during Memory inspection");
    assert(await linked(), "Memory lost the stationary cursor on refresh");
    if (y === 520) await page.screenshot({ path: output + "/web-paging.png" });
    await page.mouse.move(482, 65);
    const leaveDeadline = Date.now() + 3000;
    while (await linked()) {
      assert(Date.now() < leaveDeadline, "Memory cursor stayed after leaving the plots");
    }
  }
}
