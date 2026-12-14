//! Load only visible applications. The table can reorder before a reply arrives,
//! so cache by executable or bundle, never by row position or PID.
use super::{super::artwork, *};
use crate::{
    fonts::fa,
    platform::inventory::apps::{AppIcon, ProcessIcons},
    process::ProcessKind,
    settings::Motion,
};
use std::collections::{HashMap, HashSet};

const CAPACITY: usize = 128;
struct Image {
    icon: Option<AppIcon>,
    appear: Transition,
    last: u64,
}
pub(in crate::ui::pages) type Shared = Rc<RefCell<Cache>>;

pub(in crate::ui::pages) fn shared(state: &AppState) -> Shared {
    let worker = state
        .services()
        .filter(|s| !s.is_demo())
        .and_then(|s| s.process_icons());
    Rc::new(RefCell::new(Cache::new(worker)))
}

pub(in crate::ui::pages) struct Cache {
    worker: Option<ProcessIcons>,
    pending: HashSet<String>,
    ready: HashMap<String, Image>,
    stamp: u64,
}
impl Cache {
    pub fn new(worker: Option<ProcessIcons>) -> Self {
        Self {
            worker,
            pending: HashSet::new(),
            ready: HashMap::new(),
            stamp: 0,
        }
    }
    pub fn poll(&mut self, motion: Motion) {
        let Some(worker) = &self.worker else { return };
        while let Ok((key, icon)) = worker.results.try_recv() {
            self.pending.remove(&key);
            if self.ready.len() >= CAPACITY {
                if let Some(old) = self
                    .ready
                    .iter()
                    .min_by_key(|(_, v)| v.last)
                    .map(|(k, _)| k.clone())
                {
                    self.ready.remove(&old);
                }
            }
            self.stamp += 1;
            self.ready.insert(
                key,
                Image {
                    icon,
                    appear: Transition::navigation(0., 1., motion),
                    last: self.stamp,
                },
            );
        }
    }
    fn get(&mut self, path: &str) -> Option<&mut Image> {
        let worker = self.worker.as_ref()?;
        if let Some(image) = self.ready.get_mut(path) {
            self.stamp += 1;
            image.last = self.stamp;
            return Some(image);
        }
        if !self.pending.contains(path) && worker.requests.try_send(path.to_owned()).is_ok() {
            self.pending.insert(path.to_owned());
        }
        None
    }
    pub fn paint(
        &mut self,
        ctx: &mut dyn DrawCtx,
        r: Rect,
        row: &ProcessRow,
        replay: bool,
        motion: Motion,
        row_alpha: f64,
    ) {
        let path = row.exe.as_deref().unwrap_or_default();
        let bundle = artwork::bundle(path);
        let app = bundle.is_some() || row.kind == ProcessKind::Application;
        let image = (app && !replay && !row.is_exited() && !path.is_empty())
            .then(|| self.get(bundle.unwrap_or(path)))
            .flatten();
        let Some(Image {
            icon: Some(icon),
            appear,
            ..
        }) = image
        else {
            paint_badge(ctx, r, row, app, bundle);
            return;
        };
        if motion == Motion::Off && appear.is_animating() {
            *appear = Transition::navigation(1., 1., motion);
        }
        let t = appear.tick();
        // The first frame is the original badge. Blend within the parent
        // row's disclosure fade and leave the settled image on the fast path.
        if t < 1. {
            ctx.save();
            ctx.set_global_alpha(row_alpha * (1. - t));
            paint_badge(ctx, r, row, app, bundle);
            ctx.set_global_alpha(row_alpha * t);
        }
        let x = r.x + r.width / 2.;
        let factor = r.width.min(r.height) / 22.;
        let y = r.y + r.height / 2.;
        if t > 0. {
            let half = (8. + 3. * t) * factor;
            artwork::paint_icon(ctx, icon, x - half, y - half, 2. * half);
        }
        if t < 1. {
            ctx.restore();
        }
    }
}

fn paint_badge(ctx: &mut dyn DrawCtx, r: Rect, row: &ProcessRow, app: bool, bundle: Option<&str>) {
    let x = r.x + r.width / 2.;
    let factor = r.width.min(r.height) / 22.;
    let y = r.y + r.height / 2.;
    let v = current_visuals();
    let (glyph, color) = if app {
        let name = bundle
            .and_then(|s| s.rsplit('/').next()?.strip_suffix(".app"))
            .unwrap_or(&row.name);
        artwork::badge(name)
    } else {
        (fa::COGS, v.text_dim)
    };
    ctx.begin_path();
    let half = 9. * factor;
    ctx.rounded_rect(x - half, y - half, 2. * half, 2. * half, 5. * factor);
    ctx.set_fill_color(v.window_fill.lerp(color, 0.17));
    ctx.fill();
    ctx.set_font_size((11. * factor).max(10.));
    ctx.set_fill_color(if app {
        color.lerp(v.text_color, 0.32)
    } else {
        color
    });
    let text = glyph.to_string();
    if let Some(m) = ctx.measure_text(&text) {
        ctx.fill_text(
            &text,
            x - m.width / 2.,
            r.y + m.centered_baseline_y(r.height),
        );
    }
}

pub(in crate::ui::pages) fn view(
    cache: &Shared,
    state: &AppState,
    fonts: &Fonts,
    snapshot: Option<&Arc<Snapshot>>,
    key: ProcessKey,
    size: f64,
) -> View {
    Box::new(
        SizedBox::new()
            .with_width(size)
            .with_height(size)
            .with_v_anchor(VAnchor::CENTER)
            .with_child(Box::new(ProcessIcon {
                cache: cache.clone(),
                state: state.clone(),
                fonts: fonts.clone(),
                snapshot: snapshot.cloned(),
                key,
                bounds: Rect::default(),
                children: vec![],
            })),
    )
}

struct ProcessIcon {
    cache: Shared,
    state: AppState,
    fonts: Fonts,
    snapshot: Option<Arc<Snapshot>>,
    key: ProcessKey,
    bounds: Rect,
    children: Vec<View>,
}

impl Widget for ProcessIcon {
    fn type_name(&self) -> &'static str {
        "ProcessIcon"
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn on_event(&mut self, _: &agg_gui::Event) -> EventResult {
        EventResult::Ignored
    }
    fn layout(&mut self, available: agg_gui::Size) -> agg_gui::Size {
        available
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let Some(row) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.processes.value())
            .and_then(|table| table.get(&self.key))
        else {
            return;
        };
        ctx.set_font(self.fonts.ui.clone());
        self.cache.borrow_mut().paint(
            ctx,
            Rect::new(0., 0., self.bounds.width, self.bounds.height),
            row,
            self.state.replaying(),
            self.state.settings().motion,
            1.,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::clock;
    use std::sync::mpsc::{channel, sync_channel};

    #[test]
    fn helper_artwork_shares_the_outer_bundle() {
        let app = "/Applications/Browser.app";
        assert_eq!(
            artwork::bundle(&format!("{app}/Contents/MacOS/Browser")),
            Some(app)
        );
        assert_eq!(
            artwork::bundle(&format!(
                "{app}/Contents/Helpers/Renderer.app/Contents/MacOS/Renderer"
            )),
            Some(app)
        );
        assert_eq!(artwork::bundle("/bin/sh"), None);
        assert_eq!(artwork::bundle("Relative.app/Contents/MacOS/Tool"), None);
    }

    #[test]
    fn a_late_icon_blends_from_the_badge_and_settles_at_each_rate() {
        use std::time::Duration;
        let _clock = clock::scoped_virtual(None);
        agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let mut row = ProcessRow::new(ProcessKey::new(42, 1), "Editor");
        row.kind = ProcessKind::Application;
        row.exe = Some(r"C:\Editor.exe".into());
        for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
            let (requests, paths) = sync_channel(1);
            let (reply, results) = channel();
            let mut cache = Cache::new(Some(ProcessIcons { requests, results }));
            let mut frame = |ms| {
                clock::advance(Duration::from_millis(ms));
                cache.poll(mode);
                let mut fb = agg_gui::Framebuffer::new(22, 22);
                let mut ctx = agg_gui::GfxCtx::new(&mut fb);
                ctx.set_font(fonts.ui.clone());
                cache.paint(&mut ctx, Rect::new(0., 0., 22., 22.), &row, false, mode, 1.);
                fb.pixels().to_vec()
            };
            let badge = frame(0);
            let pixels = [40, 220, 60, 255].repeat(AppIcon::LEN / 4);
            reply
                .send((paths.try_recv().unwrap(), AppIcon::new(pixels)))
                .unwrap();
            let first = frame(0);
            let midway = frame(70);
            let settled = frame(140);
            assert!(settled != badge);
            assert!(settled == frame(300));
            if mode == Motion::Off {
                assert!(first == settled && midway == settled);
            } else {
                assert!(first == badge, "reply popped into view at {mode:?}");
                assert!(midway != badge && midway != settled);
                // The center is fully covered by both opaque endpoints.
                // A resize without alpha blending would already be solid.
                let center = (11 * 22 + 11) * 4 + 3;
                assert_eq!(settled[center], 255);
                assert!((1..255).contains(&midway[center]));
            }
            assert!(paths.try_recv().is_err());
        }
    }

    #[test]
    fn late_replies_follow_the_path_and_full_queues_retry_without_blocking() {
        let _clock = clock::scoped_virtual(None);
        let (requests, paths) = sync_channel(1);
        let (reply, results) = channel();
        let mut cache = Cache::new(Some(ProcessIcons { requests, results }));
        assert!(cache.get("a").is_none());
        assert!(cache.get("b").is_none());
        assert_eq!(paths.try_recv().unwrap(), "a");
        assert!(cache.get("a").is_none());
        assert!(paths.try_recv().is_err());
        assert!(cache.get("b").is_none());
        assert_eq!(paths.try_recv().unwrap(), "b");
        reply.send(("b".into(), None)).unwrap();
        reply
            .send(("a".into(), AppIcon::new(vec![255; AppIcon::LEN])))
            .unwrap();
        cache.poll(Motion::Fps60);
        assert!(cache.get("b").unwrap().icon.is_none());
        let a = cache.get("a").unwrap();
        assert!(a.icon.is_some());
        assert_eq!(a.appear.tick(), 0.);
        clock::advance(std::time::Duration::from_millis(80));
        assert!((0.01..0.99).contains(&a.appear.tick()));
        assert!(paths.try_recv().is_err());
        for n in 0..CAPACITY {
            let id = n.to_string();
            cache.get(&id);
            reply.send((paths.try_recv().unwrap(), None)).unwrap();
            cache.poll(Motion::Off);
            cache.get("a");
        }
        assert_eq!(cache.ready.len(), CAPACITY);
        assert!(!cache.ready.contains_key("b"));
        assert!(cache.get("a").unwrap().icon.is_some());
    }
}
