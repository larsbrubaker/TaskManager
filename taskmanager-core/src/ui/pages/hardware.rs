//! Hardware inventory and CPU topology. System Info follows the machine
//! inventory; only the processor charts subscribe to individual samples.

use super::{
    performance::{fixed, scroll},
    *,
};
use crate::fonts::fa;
use crate::{format::format_bytes, MachineInfo};
use agg_gui::{Rebuilder, SizedBox};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(serde::Serialize)]
struct Section {
    #[serde(skip)]
    icon: char,
    title: &'static str,
    items: Vec<(String, String)>,
    #[serde(skip)]
    groups: Vec<usize>,
}
impl Section {
    fn new(title: &'static str, icon: char) -> Self {
        Self {
            title,
            icon,
            items: vec![],
            groups: vec![],
        }
    }
    fn group(&mut self, name: &str, value: impl Into<String>) {
        self.groups.push(self.items.len());
        self.add(name, value);
    }
    fn add(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.items.push((name.into(), value.into()));
    }
    fn read<T: std::fmt::Display>(&mut self, name: &str, value: &Reading<T>) {
        if !value.is_unsupported() {
            self.add(name, display(value.as_ref(), ToString::to_string));
        }
    }
}

fn sections(m: &MachineInfo, fonts: &Fonts) -> Vec<Section> {
    let mut overview = Section::new("Overview", fa::LAPTOP);
    overview.read("Computer name", &m.machine_name);
    overview.read("Model", &m.model);
    overview.read("Operating system", &m.os_name);
    overview.read("Version", &m.os_version);
    overview.read("Processor", &m.cpu.brand);
    overview.add("Physical memory", display(m.memory.total, format_bytes));
    overview.read("Primary IP address", &m.primary_ip);

    let mut cpu = Section::new("Processor", fa::MICROCHIP);
    cpu.read("Name", &m.cpu.brand);
    cpu.read("Vendor", &m.cpu.vendor);
    cpu.read("Physical cores", &m.cpu.physical_cores);
    if m.cpu.logical_cores > 0 {
        cpu.add("Logical processors", m.cpu.logical_cores.to_string());
    }
    for group in &m.cpu.core_classes {
        cpu.add(
            format!("{} cores", group.name),
            group.logical_indices.len().to_string(),
        );
    }
    let nodes = m.cpu.numa_count();
    if nodes > 0 {
        cpu.add("NUMA nodes", nodes.to_string());
    }
    if let Reading::Value(mhz) = m.cpu.base_mhz {
        cpu.add("Base speed", format!("{:.2} GHz", mhz / 1000.));
    }
    for (name, value) in super::performance::cpu::policy(&m.cpu) {
        cpu.add(name, value);
    }
    cpu.read("Sockets", &m.cpu.sockets);
    cpu.read("Virtualization", &m.cpu.virtualization);
    if let Reading::Value(vm) = m.cpu.is_vm {
        cpu.add("Virtual machine", if vm { "Yes" } else { "No" });
    }
    for (name, bytes) in [
        ("L1 cache", m.cpu.l1),
        ("L2 cache", m.cpu.l2),
        ("L3 cache", m.cpu.l3),
    ] {
        if bytes.is_value() {
            let mut value = display(bytes, format_bytes);
            if let Some(detail) = super::performance::cpu::cache_detail(&m.cpu, name, fonts) {
                value.push_str(&format!("  ·  {detail}"));
            }
            cpu.add(name, value);
        }
    }

    let mut ram = Section::new("Memory", fa::TH_LARGE);
    ram.add("Installed", display(m.memory.total, format_bytes));
    ram.read("Type", &m.memory.kind);
    ram.read("Speed (MT/s)", &m.memory.speed_mts);
    ram.read("Form factor", &m.memory.form_factor);
    ram.read("Slots used", &m.memory.slots_used);
    ram.read("Total slots", &m.memory.slots_total);

    let mut graphics = Section::new("Graphics & compute", fa::TELEVISION);
    for g in &m.gpus {
        graphics.group("Graphics processor", &g.name);
        graphics.read("GPU cores", &g.cores);
    }
    for n in &m.npus {
        graphics.group("Neural processor", &n.name);
        if n.cores.is_value() {
            graphics.read("NPU cores", &n.cores);
        }
        graphics.read("Hardware blocks", &n.blocks);
    }

    let mut disks = Section::new("Storage", fa::HDD_O);
    for d in &m.disks {
        disks.group(if d.is_system { "System disk" } else { "Disk" }, &d.name);
        disks.add("Identifier", &d.id);
        if d.model.value().is_some_and(|m| m != &d.name) {
            disks.read("Model", &d.model);
        }
        disks.add("Capacity", display(d.capacity, format_bytes));
        if let Some(bytes) = d.block_size() {
            disks.add("Block size", crate::format::whole_bytes(bytes.into()));
        }
    }
    let mut networks = Section::new("Network", fa::GLOBE);
    for n in &m.networks {
        networks.group("Interface", format!("{}  ({})", n.name, n.id));
        networks.read("Hardware address", &n.mac);
        if let Some(mtu) = n.mtu() {
            networks.add("MTU", crate::format::whole_bytes(mtu.into()));
        }
        for address in &n.ipv4 {
            networks.add("IPv4", address);
        }
        for address in &n.ipv6 {
            networks.add("IPv6", address);
        }
        if let Some((rx, tx)) = n.link_speeds() {
            use crate::format::format_link_speed;
            if rx == tx {
                networks.add("Link speed", format_link_speed(rx));
            } else {
                networks.add("Receive link speed", format_link_speed(rx));
                networks.add("Send link speed", format_link_speed(tx));
            }
        }
    }
    let mut sensors = Section::new("Sensors", fa::THERMOMETER_HALF);
    for sensor in &m.sensors {
        sensors.add(&sensor.name, format!("{:?}", sensor.kind));
    }
    vec![overview, cpu, ram, graphics, disks, networks, sensors]
        .into_iter()
        .filter(|s| !s.items.is_empty())
        .collect()
}

pub(in crate::ui) fn reload(s: &AppState, f: &Fonts) -> View {
    use crate::ui::SecondaryButton;
    let (key, state, f) = (s.clone(), s.clone(), f.clone());
    Box::new(
        Rebuilder::new(
            move || key.system_info().version.get(),
            move || {
                let caption = if state.system_info().refreshing.get() {
                    "Reloading…"
                } else {
                    "Reload"
                };
                let (check, action) = (state.clone(), state.clone());
                Box::new(
                    agg_gui::Button::new(f.tr(caption), f.ui.clone())
                        .secondary()
                        .with_enabled_fn(move || {
                            check.telemetry().is_some()
                                && !check.replaying()
                                && !check.diagnostics().recording
                                && !check.system_info().refreshing.get()
                        })
                        .with_v_anchor(VAnchor::CENTER)
                        .with_name("machine-reload")
                        .on_click(move || action.reload_machine()),
                )
            },
        )
        .with_v_anchor(VAnchor::CENTER),
    )
}

fn export(s: &AppState, f: &Fonts) -> View {
    let (key, state, f) = (s.clone(), s.clone(), f.clone());
    Box::new(
        Rebuilder::new(
            move || key.system_info().version.get(),
            move || {
                let info = state.system_info();
                if info.pending.borrow().is_some() {
                    return Box::new(label(&f, f.tr("Saving…"), 13.));
                }
                let (action, fonts) = (state.clone(), f.clone());
                let menu =
                    agg_gui::ComboBox::new(vec![f.tr("Plain text"), "JSON"], 0, f.ui.clone())
                        .with_no_selection(f.tr("Export…"))
                        .with_name("machine-export")
                        .with_v_anchor(VAnchor::CENTER)
                        .on_change(move |index| {
                            let Some(data) = action.telemetry() else {
                                return;
                            };
                            let tabs = sections(data.machine(), &fonts);
                            drop(data);
                            if index == 1 {
                                action.export_system(
                                    "json",
                                    serde_json::to_string_pretty(&tabs).map_err(|e| e.to_string()),
                                );
                            } else {
                                let mut report = String::new();
                                for tab in tabs {
                                    report.push_str(&format!("[{}]\n", fonts.tr(tab.title)));
                                    for (name, value) in &tab.items {
                                        report.push_str(&format!(
                                            "{}\t{}\n",
                                            tab.field(&fonts, name),
                                            tab.display_value(&fonts, name, value)
                                        ));
                                    }
                                    report.push('\n');
                                }
                                action.export_system("txt", Ok(report));
                            }
                        });
                let mut line = FlexRow::new()
                    .with_fit_width(true)
                    .with_gap(8.)
                    .with_v_anchor(VAnchor::CENTER);
                if let Some(error) = info.error.borrow().as_ref() {
                    line = line.add(Box::new(
                        label(&f, f.tr("Export failed"), 12.)
                            .with_name("machine-export-error")
                            .with_tooltip(error),
                    ));
                }
                Box::new(
                    line.add(Box::new(
                        SizedBox::fixed(136., 30.)
                            .with_v_anchor(VAnchor::CENTER)
                            .with_child(Box::new(menu)),
                    )),
                )
            },
        )
        .with_v_anchor(VAnchor::CENTER),
    )
}

impl Section {
    fn field<'a>(&self, f: &Fonts, name: &'a str) -> &'a str {
        if self.title == "Sensors" {
            name
        } else {
            f.tr(name)
        }
    }
    fn display_value<'a>(&self, f: &Fonts, name: &str, value: &'a str) -> &'a str {
        if self.title == "Sensors" || name == "Virtualization" {
            f.tr(value)
        } else {
            value
        }
    }
    fn details(&self, s: &AppState, f: &Fonts, offset: Rc<Cell<f64>>) -> View {
        let v = current_visuals();
        let mut rows = FlexColumn::new()
            .with_h_anchor(HAnchor::STRETCH)
            .with_gap(1.);
        for (i, (name, value)) in self.items.iter().enumerate() {
            let value = self.display_value(f, name, value);
            let group = self.groups.binary_search(&i).is_ok();
            let mut line = row();
            if group {
                line = line.with_name(format!("fact-group-{i}"));
            }
            let name = self.field(f, name);
            let item = line
                .with_padding(9.)
                .with_v_anchor(VAnchor::STRETCH)
                .with_background(if group {
                    v.window_fill.lerp(v.accent, 0.14)
                } else if i % 2 == 0 {
                    v.panel_fill
                } else {
                    v.window_fill
                })
                .add_flex(
                    Box::new(
                        label(f, name, 13.)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(name),
                    ),
                    1.,
                )
                .add_flex(
                    Box::new(
                        label(f, value, 14.)
                            .with_strong(group)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(value)
                            .with_name(format!("fact-{i}")),
                    ),
                    2.,
                );
            rows = rows.add(fixed(40., Box::new(item)));
        }
        let mut heading = row()
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                label(f, self.icon.to_string(), 21.).with_color(v.accent),
            ))
            .add_flex(
                Box::new(
                    label(f, f.tr(self.title), 23.)
                        .with_name("category-title")
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_ellipsis_if_clipped(true)
                        .with_tooltip(f.tr(self.title)),
                ),
                1.,
            );
        if s.system_info().export.get().is_some() {
            heading = heading.add(export(s, f));
        }
        card(column().add(fixed(36., Box::new(heading))).add_flex(
            Box::new(performance::vertical_scroll(Box::new(rows)).with_offset_cell(offset)),
            1.,
        ))
    }

    fn button(&self, s: &AppState, f: &Fonts, i: usize, active: bool) -> View {
        let v = current_visuals();
        let name = self.title;
        let state = s.clone();
        let line = row()
            .with_v_anchor(VAnchor::STRETCH)
            .with_inner_padding(agg_gui::Insets::from_sides(14., 6., 0., 0.))
            .add(Box::new(
                SizedBox::new()
                    .with_width(18.)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_child(Box::new(
                        label(f, self.icon.to_string(), 15.).with_color(if active {
                            v.accent
                        } else {
                            v.text_dim
                        }),
                    )),
            ))
            .add_flex(
                Box::new(
                    label(f, f.tr(name), 14.)
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_ellipsis_if_clipped(true)
                        .with_tooltip(f.tr(name))
                        .with_name(format!("category-label-{i}")),
                ),
                1.,
            );
        Box::new(
            Clickable::new(fixed(40., Box::new(line)))
                .with_h_anchor(HAnchor::STRETCH)
                .with_corner_radius(7.)
                .on_click(move || {
                    if state.system_info().category.replace(name) != name {
                        state.browse().hardware.slide.borrow_mut().changed();
                    }
                    agg_gui::animation::request_draw();
                })
                .with_name(format!("category-{i}")),
        )
    }
}

#[derive(Default)]
pub(crate) struct Presentation {
    slide: Rc<RefCell<navigation::Slide>>,
    shown: Cell<Option<&'static str>>,
    offset: Rc<Cell<f64>>,
    fade: navigation::Reveal,
}

pub fn system(state: &AppState, fonts: &Fonts) -> View {
    let (key, state, f) = (state.clone(), state.clone(), fonts.clone());
    let presentation = state.browse().hardware.clone();
    // Retain the previous Arc until the next rebuild so its identity cannot be reused.
    let machine: RefCell<Option<std::sync::Arc<MachineInfo>>> = RefCell::new(None);
    let version = Cell::new(0u64);
    let previous = Cell::new(("", crate::settings::Motion::Off));
    Box::new(
        Rebuilder::new(
            move || {
                let current = key.telemetry().map(|d| d.machine().clone());
                let selection = (key.system_info().category.get(), key.settings().motion);
                let unchanged = match (machine.borrow().as_ref(), current.as_ref()) {
                    (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
                if previous.replace(selection) != selection || !unchanged {
                    machine.replace(current);
                    version.set(version.get().wrapping_add(1));
                }
                version.get()
            },
            move || {
                let Some(data) = state.telemetry() else {
                    return Box::new(label(&f, f.tr("Reading machine information…"), 14.));
                };
                let tabs = sections(data.machine(), &f);
                let active = tabs
                    .iter()
                    .position(|tab| tab.title == state.system_info().category.get())
                    .unwrap_or_default();
                let tab = &tabs[active];
                let mode = state.settings().motion;
                let buttons = tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| t.button(&state, &f, i, i == active))
                    .collect();
                let list = navigation::list(
                    buttons,
                    active,
                    navigation::RowStyle::Category(44.),
                    presentation.slide.clone(),
                    mode,
                    "category-marker",
                );
                let changed = presentation
                    .shown
                    .replace(Some(tab.title))
                    .is_some_and(|old| old != tab.title);
                if changed {
                    presentation.offset.set(0.);
                }
                let details = tab.details(&state, &f, presentation.offset.clone());
                let pane = presentation.fade.wrap_at(
                    changed,
                    mode,
                    details,
                    presentation.slide.borrow_mut().detail_start(),
                );
                Box::new(
                    row()
                        .with_padding(14.)
                        .with_v_anchor(VAnchor::STRETCH)
                        .add(Box::new(
                            SizedBox::new()
                                .with_width(211.)
                                .with_v_anchor(VAnchor::STRETCH)
                                .with_child(scroll(list)),
                        ))
                        .add_flex(pane, 1.),
                )
            },
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH),
    )
}

mod processor;
pub use processor::processor;
