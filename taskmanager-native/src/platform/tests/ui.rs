//! Drive the native providers through the production UI at minimum window size.
use agg_gui::{
    widget::{find_widget_by_id, find_widget_screen_rect},
    App, Framebuffer, GfxCtx, Label, MouseButton, Size,
};

pub(in crate::platform) fn frame(app: &mut App, fb: &mut Framebuffer) {
    agg_gui::ui_thread::invoke_pending_actions();
    app.layout(Size::new(1100., 700.));
    app.paint(&mut GfxCtx::new(fb));
}
pub(in crate::platform) fn text(app: &App, id: &str) -> String {
    find_widget_by_id(app.root(), id)
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<Label>())
        .unwrap()
        .text_str()
        .to_string()
}
pub(in crate::platform) fn click(app: &mut App, fb: &mut Framebuffer, id: &str) {
    let r = find_widget_screen_rect(app.root(), id).unwrap();
    let (x, y) = (r.x + r.width / 2., 700. - r.y - r.height / 2.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Default::default());
    app.on_mouse_up(x, y, MouseButton::Left, Default::default());
    frame(app, fb);
}
