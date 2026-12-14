// Vite fingerprints the bindings, inline snippets and binary as one build.
// A relative base lets the same bundle run at / or under a project path.
const canvas = document.querySelector("canvas");
async function boot() {
  const { default: init, has_presented } = await import("../taskmanager-wasm/pkg/taskmanager_wasm.js");
  await init();
  function checkFrame() {
    if (has_presented()) canvas.dataset.ready = "true";
    else if (canvas.isConnected && canvas.style.display !== "none") requestAnimationFrame(checkFrame);
  }
  checkFrame();
}

boot().catch(error => {
  console.error("TaskManager failed to load", error);
  // Once a GPU context exists the web shell handles errors itself.
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  canvas.width = canvas.clientWidth;
  canvas.height = canvas.clientHeight;
  ctx.fillStyle = document.documentElement.classList.contains("dark") ? "#eee" : "#222";
  ctx.font = "16px system-ui";
  ctx.fillText("TaskManager could not load. Reload the page to try again.", 20, 48, canvas.width - 40);
});
