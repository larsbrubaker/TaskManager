//! Keep the file search, open menus and caret mounted as the sidebar slides.
//! At narrow widths the selected values take the place of the menu captions.
use super::*;
use agg_gui::{DrawCtx, Rect, Size};

pub(super) fn build(disk: Rc<Disk>, f: &Fonts) -> View {
    let filter = disk.files.clone();
    let search = crate::ui::shortcuts::filter(disk.state(), f, "Filter by name")
        .with_padding(6.)
        .on_change(move |term| filter.update(|d| d.query = term.trim().to_lowercase()))
        .with_name("inventory-search");
    let grouping = disk.clone();
    let group = ComboBox::new(
        ["File size", "File type", "Folder"]
            .map(|s| f.tr(s))
            .to_vec(),
        disk.group.get(),
        f.ui.clone(),
    )
    .with_name("disk-group")
    .with_selected_cell(disk.group.clone())
    .on_change(move |i| {
        grouping.focus.set(None);
        grouping.group.set(i);
        if grouping.files.data.borrow().scope.is_some() {
            grouping.files.view.scope.set(None);
            grouping.files.update(|d| d.scope = None);
        }
        grouping.change();
    });
    let tree = disk.treemap.clone();
    let modes = ComboBox::new(
        ["Balls", "Treemap"].map(|s| f.tr(s)).to_vec(),
        usize::from(tree.get()),
        f.ui.clone(),
    )
    .with_item_name(1, "disk-view-treemap")
    .with_item_name(0, "disk-view-balls")
    .on_change(move |v| {
        tree.set(v == 1);
        agg_gui::animation::request_draw();
    })
    .with_name("disk-view");
    // Reserve the larger localized label for both states.
    let button_width = ["Largest files", "Hide files"]
        .into_iter()
        .map(|title| {
            Button::new(f.tr(title), f.ui.clone())
                .secondary()
                .layout(Size::new(400., 34.))
                .width
        })
        .fold(0., f64::max);
    let expand = disk.clone();
    let (key, fonts) = (disk.clone(), f.clone());
    let toggle = Rebuilder::new(
        move || u64::from(key.expanded.get()),
        move || {
            let click = expand.clone();
            Box::new(
                Button::new(
                    fonts.tr(if expand.expanded.get() {
                        "Hide files"
                    } else {
                        "Largest files"
                    }),
                    fonts.ui.clone(),
                )
                .secondary()
                .with_min_size(Size::new(button_width, 0.))
                .with_name("disk-expand")
                .on_click(move || {
                    click.expanded.set(!click.expanded.get());
                    click.change();
                }),
            )
        },
    );
    let opacity = Rc::new(Cell::new(0.));
    let caption = |name| {
        Box::new(agg_gui::widgets::Opacity::new(
            opacity.clone(),
            Box::new(label(f, f.tr(name), 14.).with_dim(true)),
        ))
    };
    Box::new(Filters {
        bounds: Rect::default(),
        controls: vec![
            Box::new(toggle),
            Box::new(search),
            Box::new(group),
            Box::new(modes),
            caption("Group"),
            caption("View"),
        ],
        opacity,
    })
}

struct Filters {
    bounds: Rect,
    controls: Vec<View>,
    opacity: Rc<Cell<f64>>,
}

impl Widget for Filters {
    fn type_name(&self) -> &'static str {
        "DiskFilters"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn children(&self) -> &[View] {
        &self.controls
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.controls
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::STRETCH
    }
    fn layout(&mut self, size: Size) -> Size {
        let [toggle, search, group, view, group_caption, view_caption] =
            self.controls.as_mut_slice()
        else {
            return size;
        };
        let button = toggle.layout(size);
        let group_label = group_caption.layout(size);
        let view_label = view_caption.layout(size);
        let labels = group_label.width + view_label.width + 20.;
        let space = size.width - button.width - 30.;
        // Grow the gaps continuously before fading in the captions. A
        // breakpoint here would make the caret jump during sidebar motion.
        let spare = space - 270. - 150.;
        let reserved = spare.clamp(0., labels);
        self.opacity.set(((spare - labels) / 32.).clamp(0., 1.));
        let available = space - reserved;
        let menus = (available - 110.).clamp(0., 270.);
        let group_width = (menus * 0.45).round();
        let mut x = 0.;
        let mut place = |control: &mut View, measured: Size, fraction: f64| {
            let y = (size.height - measured.height) * 0.5;
            control.set_bounds(Rect::new(x, y, measured.width, measured.height));
            x += (measured.width + 10.) * fraction;
        };
        place(toggle, button, 1.);
        let field = search.layout(Size::new((available - menus).max(0.), size.height));
        place(search, field, 1.);
        place(group_caption, group_label, reserved / labels);
        let grouping = group.layout(Size::new(group_width, size.height));
        place(group, grouping, 1.);
        place(view_caption, view_label, reserved / labels);
        let mode = view.layout(Size::new(menus - group_width, size.height));
        place(view, mode, 1.);
        size
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &agg_gui::Event) -> EventResult {
        EventResult::Ignored
    }
}
