//! Shared fallback colors and glyphs keep applications recognizable across pages.
use super::*;
use crate::{fonts::fa, platform::inventory::apps::AppIcon};

pub(super) fn badge(name: &str) -> (char, Color) {
    let (glyph, ch) = match name {
        "Calendar" => (fa::CALENDAR, Channel::Thermals),
        "Chat" => (fa::COMMENTS, Channel::Cpu),
        "Code Editor" => (fa::CODE, Channel::Network),
        "Web Browser" => (fa::GLOBE, Channel::Memory),
        _ => {
            let palette = [
                Channel::Network,
                Channel::Memory,
                Channel::Disk,
                Channel::Npu,
                Channel::Gpu,
                Channel::Cpu,
            ];
            let hash = name
                .bytes()
                .fold(0usize, |a, c| a.wrapping_mul(31).wrapping_add(c as usize));
            (
                name.chars().next().unwrap_or(fa::TH_LARGE),
                palette[hash % palette.len()],
            )
        }
    };
    (glyph, ink(ch))
}

pub(super) fn paint_icon(
    ctx: &mut dyn agg_gui::DrawCtx,
    icon: &AppIcon,
    x: f64,
    y: f64,
    size: f64,
) {
    ctx.draw_image_rgba_arc(
        icon.pixels(),
        AppIcon::SIDE,
        AppIcon::SIDE,
        x,
        y,
        size,
        size,
    );
}

/// A bundle's main executable and its nested helpers share one visual identity.
pub(super) fn bundle(path: &str) -> Option<&str> {
    let index = path.find(".app/Contents/")?;
    path.starts_with('/').then_some(&path[..index + 4])
}
