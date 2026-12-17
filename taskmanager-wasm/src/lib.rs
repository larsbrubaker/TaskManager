//! # WebAssembly shell for the TaskManager demo
//!
//! Thinnest possible browser shim: the canvas, the WebGPU / WebGL2 surface, the
//! requestAnimationFrame loop, DOM input and DPR tracking all belong to
//! `agg-gui-web-shell`. This crate installs the theme and fonts and boots the shared app
//! from `taskmanager-core` on the canvas with id [`CANVAS_ID`]. Match System follows the
//! browser's `prefers-color-scheme` (watched with `matchMedia`, so it switches live). The
//! simulated demo machine (PLAN §4.3) advances on scheduled UI ticks.
//!
//! On native targets the crate is empty (it is a workspace member only so fmt and clippy
//! cover it).

#![cfg(target_arch = "wasm32")]

use agg_gui_web_shell::{
    agg_gui::App, start, RedrawPolicy, WebShellConfig, WebShellError, WebShellHost,
};
use taskmanager_core::{
    build_app, install_theme_and_fonts,
    settings::{Settings, SettingsStore},
    AppState, APP_TITLE,
};
use wasm_bindgen::prelude::*;

/// `id` of the canvas the page provides.
pub const CANVAS_ID: &str = "taskmanager-canvas";

#[wasm_bindgen(inline_js = "function taskmanager_scheme() { \
    try { return window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null; } \
    catch (e) { return null; } } \
    export function taskmanager_prefers_dark() { \
    const q = taskmanager_scheme(); return q ? q.matches : undefined; } \
    export function taskmanager_watch_color_scheme(cb) { \
    const q = taskmanager_scheme(); if (!q || !q.addEventListener) { return false; } \
    q.addEventListener('change', (e) => cb(e.matches)); return true; }")]
extern "C" {
    /// The page's `prefers-color-scheme: dark` (`None` without `matchMedia`).
    fn taskmanager_prefers_dark() -> Option<bool>;
    /// Call `cb(dark)` whenever `prefers-color-scheme` changes; false when it cannot.
    fn taskmanager_watch_color_scheme(cb: &Closure<dyn Fn(bool)>) -> bool;
}

#[wasm_bindgen(inline_js = r#"
    const key = "taskmanager.settings.v1";
    export function tm_read() { return localStorage.getItem(key); }
    export function tm_write(s) { localStorage.setItem(key, s); }
    const query = () => window.matchMedia?.("(prefers-reduced-motion: reduce)");
    export function tm_reduced_motion() { return !!query()?.matches; }
    export function tm_watch_motion(cb) {
        const media = query();
        if (!media?.addEventListener) return false;
        media.addEventListener("change", event => cb(event.matches));
        return true;
    }"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    fn tm_watch_motion(cb: &Closure<dyn Fn(bool)>) -> Result<bool, JsValue>;
    #[wasm_bindgen(catch)]
    fn tm_reduced_motion() -> Result<bool, JsValue>;
    #[wasm_bindgen(catch)]
    fn tm_read() -> Result<Option<String>, JsValue>;
    #[wasm_bindgen(catch)]
    fn tm_write(s: &str) -> Result<(), JsValue>;
}
#[wasm_bindgen(inline_js = r#"
export function tm_report(ext, body) {
    const type = ext === "json" ? "application/json" : "text/plain;charset=utf-8";
    const url = URL.createObjectURL(new Blob([body], {type}));
    try {
        const link = document.createElement("a");
        link.href = url;
        link.download = "SystemInfo." + ext;
        link.click();
    } finally {
        setTimeout(() => URL.revokeObjectURL(url), 30000);
    }
}"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    fn tm_report(ext: &str, body: &str) -> Result<(), JsValue>;
}
struct BrowserStore;
impl SettingsStore for BrowserStore {
    fn defaults(&self) -> Settings {
        Settings::system_defaults(tm_reduced_motion().unwrap_or(false))
    }

    fn load(&self) -> Result<Option<String>, String> {
        tm_read().map_err(|_| "Browser storage unavailable".into())
    }
    fn save(&self, json: &str) -> Result<(), String> {
        tm_write(json).map_err(|_| "Browser storage unavailable".into())
    }
}

#[wasm_bindgen(start)]
pub fn main() -> Result<(), JsValue> {
    let config = WebShellConfig::new(CANVAS_ID)
        .with_app_name(APP_TITLE)
        .with_device_label("taskmanager-wasm")
        .with_redraw_policy(RedrawPolicy::Reactive);
    // Errors are already on the console and in the shell's fatal panel; returning them
    // also fails the wasm start so the page's boot code sees it.
    start(config, |init| {
        let fonts = install_theme_and_fonts(init.device_scale()).map_err(WebShellError::app)?;
        let state = AppState::new();
        // Match System: the browser's colour scheme, now and as it changes.
        state.set_system_dark(taskmanager_prefers_dark());
        let watched = state.clone();
        let on_change = Closure::<dyn Fn(bool)>::new(move |dark| {
            watched.set_system_dark(Some(dark));
        });
        if taskmanager_watch_color_scheme(&on_change) {
            // Lives as long as the page.
            on_change.forget();
        }
        state.load_settings(Box::new(BrowserStore), None);
        let watched = state.clone();
        let motion =
            Closure::<dyn Fn(bool)>::new(move |reduced| watched.set_reduced_motion(reduced));
        if tm_watch_motion(&motion).unwrap_or(false) {
            motion.forget();
        }
        // Cache the current preference even with a fixed saved rate, so
        // switching back to Match System takes effect immediately.
        if let Ok(reduced) = tm_reduced_motion() {
            state.set_reduced_motion(reduced);
        }
        state.set_system_export(|ext, body| {
            tm_report(ext, &body)
                .map(|_| None)
                .map_err(|_| "Download unavailable".into())
        });
        state.start_interactive_demo();
        Ok((build_app(&state, &fonts), DemoHost(state)))
    })
    .map_err(|err| JsValue::from_str(&err.to_string()))
}

struct DemoHost(AppState);

impl WebShellHost for DemoHost {
    fn paint(
        &mut self,
        app: &mut App,
        ctx: &mut agg_gui_web_shell::WgpuGfxCtx,
        frame: &agg_gui_web_shell::Frame,
    ) {
        taskmanager_core::paint_frame(|| agg_gui_web_shell::default_paint(app, ctx, frame));
    }

    fn on_tick(&mut self, _app: &mut App) {
        self.0.tick_demo();
    }
}

/// Signal actual presentation, since GPU initialization continues after module startup.
#[wasm_bindgen]
pub fn has_presented() -> bool {
    agg_gui_web_shell::has_presented()
}
