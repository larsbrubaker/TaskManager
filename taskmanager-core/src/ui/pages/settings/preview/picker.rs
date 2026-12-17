//! Keep the picker mounted while the plot below it receives fresh samples.
use super::*;
use crate::MachineInfo;
use std::sync::{Arc, Weak};

pub(super) type Entries = Vec<(String, String)>;

#[derive(Default)]
pub(super) struct Inventory {
    machine: Weak<MachineInfo>,
    pub(super) cpu: cpu::Sources,
    memory: Entries,
    comparisons: [bool; Comparison::ALL.len()],
    activity: [bool; paging::COUNT],
    pressure: bool,
    npus: Entries,
    gpus: gpu::Sources,
    disks: disk::Sources,
    networks: Entries,
    network_metrics: Vec<SeriesId>,
    power: Entries,
    thermal: Entries,
    has_total: bool,
    generation: Option<u64>,
    versions: [u64; CHOICES.len()],
}
fn network_metric(key: &SeriesId) -> Option<(&'static str, &str)> {
    use SeriesId::*;
    match key {
        NetRxSize(id) | NetTxSize(id) => Some(("size", id)),
        NetRxErrors(id) | NetTxErrors(id) => Some(("errors", id)),
        NetRxMulticast(id) | NetTxMulticast(id) => Some(("multicast", id)),
        NetRxDrops(id) | NetTxDrops(id) => Some(("drops", id)),
        _ => None,
    }
}

fn network_metrics(data: &TelemetryState) -> impl Iterator<Item = &SeriesId> {
    data.history().ids().filter(|id| {
        network_metric(id).is_some()
            && data
                .history()
                .get(id)
                .is_some_and(|h| h.values().rev().any(f32::is_finite))
    })
}

impl Inventory {
    pub(super) fn entries(&self, plot: Plot) -> &[(String, String)] {
        match plot {
            Plot::Memory => &self.memory,
            Plot::Npu => &self.npus,
            Plot::Energy => &self.power,
            Plot::Thermals => &self.thermal,
            Plot::Gpu => &self.gpus.entries,
            Plot::Disk => &self.disks.entries,
            Plot::Network => &self.networks,
            Plot::Cpu => &self.cpu.entries,
        }
    }
    // Do no sorting or allocation on the animation path. Even a new
    // machine snapshot needn't dismiss the menu if its options still match.
    fn update(&mut self, data: &TelemetryState, menu_open: impl FnOnce() -> bool) -> bool {
        let m = data.machine();
        let same = self.machine.as_ptr() == Arc::as_ptr(m);
        if same && self.generation == Some(data.generation()) {
            return false;
        }
        // A newly measured metric can add an option mid-keystroke. Leave
        // the open menu mounted and retry on close, unless devices changed.
        if same && menu_open() {
            return false;
        }
        self.generation = Some(data.generation());
        let total = data
            .history()
            .get(&SeriesId::SystemPower)
            .is_some_and(|h| h.values().next_back().is_some());
        let comparisons = Comparison::ALL.map(|kind| kind.available(data));
        let activities = paging::activities(data);
        let activity = activities.each_ref().map(|kind| kind.available(data));
        let pressure = pressure::available(data);
        let memory_changed = self.comparisons != comparisons
            || self.activity != activity
            || self.pressure != pressure;
        let neural = m
            .npus
            .iter()
            .filter(|n| devices::neural::has_neural_history(data, n));
        if same
            && neural
                .clone()
                .map(|n| &n.id)
                .eq(self.npus.iter().map(|(id, _)| id))
            && total == self.has_total
            && !memory_changed
            && self.cpu.matches(data)
            && self.gpus.matches(data)
            && self.disks.matches(data)
            && self.network_metrics.iter().eq(network_metrics(data))
        {
            return false;
        }
        self.has_total = total;
        self.machine = Arc::downgrade(m);
        let cpu = cpu::Sources::new(data);
        let (power, thermal) = sensors::entries(m, total);
        self.network_metrics = network_metrics(data).cloned().collect();
        // Keep the adapter order stable when the first packets arrive.
        let adapters = m.ordered_networks();
        let mut networks = adapters
            .iter()
            .map(|n| (format!("overview:{}", n.id), n.name.clone()))
            .collect::<Entries>();
        for metric in ["size", "errors", "drops", "multicast"] {
            for n in &adapters {
                if self
                    .network_metrics
                    .iter()
                    .any(|key| network_metric(key) == Some((metric, n.id.as_str())))
                {
                    networks.push((format!("{metric}:{}", n.id), n.name.clone()));
                }
            }
        }
        let disks = disk::Sources::new(data);
        let gpus = gpu::Sources::new(data);
        let npus = neural
            .map(|n| (n.id.clone(), n.name.clone()))
            .collect::<Entries>();
        // New histories can appear on a later tick. Only remount the open
        // picker if its own choices changed, preserving keyboard focus.
        let mut changed = false;
        for (plot, different) in [
            (Plot::Cpu, cpu != self.cpu),
            (Plot::Memory, memory_changed),
            (Plot::Energy, power != self.power),
            (Plot::Thermals, thermal != self.thermal),
            (Plot::Npu, npus != self.npus),
            (Plot::Network, networks != self.networks),
            (Plot::Disk, disks != self.disks),
            (Plot::Gpu, gpus != self.gpus),
        ] {
            if different {
                let version = &mut self.versions[plot as usize];
                *version = version.wrapping_add(1);
                changed = true;
            }
        }
        if !changed {
            return false;
        }
        if memory_changed {
            self.comparisons = comparisons;
            self.activity = activity;
            self.pressure = pressure;
            self.memory.clear();
            if pressure || comparisons.contains(&true) || activity.contains(&true) {
                self.memory.push(("usage".into(), "In use".into()));
                for (kind, available) in Comparison::ALL.into_iter().zip(comparisons) {
                    if available {
                        self.memory.push((kind.key().into(), kind.title().into()));
                    }
                }
                for (kind, available) in activities.into_iter().zip(activity) {
                    if available {
                        self.memory.push((kind.key.into(), kind.title.into()));
                    }
                }
                if pressure {
                    self.memory
                        .push((pressure::KEY.into(), "System pressure".into()));
                }
            }
        }
        self.cpu = cpu;
        self.power = power;
        self.thermal = thermal;
        self.npus = npus;
        self.gpus = gpus;
        self.networks = networks;
        self.disks = disks;
        true
    }
}

impl Preview {
    pub(in crate::ui::pages::settings) fn restore(
        &self,
        floating: bool,
        saved: crate::state::SettingsLocation,
    ) {
        let mut mix = self.0.borrow_mut();
        mix.floating = floating;
        mix.restore = Some(saved);
    }
}

impl Mix {
    // Resolve persisted choices only once the first readings are available.
    // A missing adapter uses the same fallback as a hot unplug.
    pub(super) fn restore_selection(&mut self, choices: &[bool; CHOICES.len()], samples: u64) {
        let Some(saved) = self.restore.take() else {
            return;
        };
        let Some((plot, ..)) = CHOICES
            .into_iter()
            .find(|(_, _, id, _)| *id == saved.preview)
        else {
            return;
        };
        let entries = self.inventory.entries(plot);
        let enabled = choices[plot as usize];
        // CPU deltas and rate counters can first appear on sample two.
        // A user choice cancels this pending restore immediately.
        if samples < 2
            && (!enabled
                || saved
                    .source
                    .as_ref()
                    .is_some_and(|key| !entries.iter().any(|(id, _)| id == key)))
        {
            self.restore = Some(saved);
            return;
        }
        if !enabled {
            return;
        }
        self.selected = plot;
        self.shown = plot;
        self.selected_ids[plot as usize] = saved
            .source
            .as_deref()
            .and_then(|key| self.resolve_source(plot, key));
        self.pin_device();
        self.shown_id = self.selected_id().map(str::to_owned);
        self.revision = self.revision.wrapping_add(1);
    }

    fn resolve_source(&self, plot: Plot, key: &str) -> Option<String> {
        let entries = self.inventory.entries(plot);
        if entries.iter().any(|(id, _)| id == key) {
            return Some(key.to_owned());
        }
        let (_, adapter) = key.split_once(':')?;
        entries
            .iter()
            .find(|(id, _)| id.strip_prefix("overview:") == Some(adapter))
            .map(|(id, _)| id.clone())
    }

    fn select_tab(&mut self, state: &AppState, plot: Plot) {
        // Resolve inactive previews on demand. Their counters may not have
        // existed when the initial graph was restored on the first sample.
        if self.selected != plot {
            let saved = state.settings_location(self.floating);
            let key = CHOICES[plot as usize].2;
            if let Some(source) = saved
                .other_sources
                .get(key)
                .and_then(|source| self.resolve_source(plot, source))
            {
                self.selected_ids[plot as usize] = Some(source);
            }
        }
        self.choose(plot, state.settings().motion);
        self.remember(state);
    }

    fn remember(&mut self, state: &AppState) {
        self.restore = None;
        state.remember_settings(self.floating, |loc| {
            let next = CHOICES[self.selected as usize].2;
            if loc.preview != next {
                if let Some(previous) = loc.source.take() {
                    loc.other_sources.insert(loc.preview.clone(), previous);
                }
                loc.other_sources.remove(next);
                loc.preview = next.into();
            }
            loc.source = self.selected_id().map(str::to_owned);
        });
    }

    // Capture the default only when the graph is first opened. A later
    // machine refresh can reorder devices without changing the live history.
    pub(super) fn pin_device(&mut self) {
        let id = &mut self.selected_ids[self.selected as usize];
        if id.is_none() {
            *id = self
                .inventory
                .entries(self.selected)
                .first()
                .map(|(key, _)| key.clone());
        }
    }
    pub(super) fn source_caption<'a>(&'a self, f: &Fonts) -> &'a str {
        if let [(key, name)] = self.inventory.entries(self.selected) {
            if matches!(self.selected, Plot::Thermals | Plot::Energy) {
                if let Some(id) = key.strip_prefix("sensor:") {
                    return if name.is_empty() { id } else { name };
                }
                return f.tr(name);
            }
        }
        f.tr("Preview")
    }
    pub(super) fn sensor_name(&self) -> Option<&str> {
        if !matches!(self.shown, Plot::Thermals | Plot::Energy) {
            return None;
        }
        let key = self.shown_id.as_deref()?;
        let id = key.strip_prefix("sensor:")?;
        self.inventory
            .entries(self.shown)
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, name)| if name.is_empty() { id } else { name.as_str() })
    }

    pub(super) fn refresh(
        &mut self,
        data: &TelemetryState,
        menu_open: impl FnOnce() -> bool,
        mode: Motion,
    ) {
        if !self.inventory.update(data, menu_open) {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        let mut lost_target = false;
        for (plot, ..) in CHOICES {
            let choice = &mut self.selected_ids[plot as usize];
            if choice
                .as_ref()
                .is_some_and(|key| !self.inventory.entries(plot).iter().any(|(id, _)| id == key))
            {
                lost_target |= plot == self.selected;
                // Losing a counter should keep the same drive or adapter.
                *choice = if matches!(plot, Plot::Gpu | Plot::Disk | Plot::Network) {
                    choice
                        .as_deref()
                        .and_then(|key| key.split_once(':'))
                        .and_then(|(_, id)| {
                            self.inventory
                                .entries(plot)
                                .iter()
                                .find(|(key, _)| key.strip_prefix("overview:") == Some(id))
                        })
                        .map(|(key, _)| key.clone())
                } else {
                    None
                };
            }
        }
        let shown = self.shown_id.as_ref().filter(|key| {
            self.inventory
                .entries(self.shown)
                .iter()
                .any(|(id, _)| id == *key)
        });
        if let Some(id) = shown {
            if lost_target && self.selected == self.shown {
                // A pending device disappeared. Prefer the still-visible device
                // over the first entry, unless the same-device overview survived.
                let target =
                    self.selected_ids[self.selected as usize].get_or_insert_with(|| id.clone());
                if target == id {
                    self.transition(mode);
                }
            }
            self.pin_device();
            return;
        }

        self.pin_device();
        if self.shown_id.is_some() {
            // Reveal a replacement even if removal happened at rest.
            // Never show an unrelated device during a pending switch.
            self.phase = 0.;
            self.transition(mode);
        } else {
            self.shown_id = self.selected_ids[self.shown as usize].clone().or_else(|| {
                self.inventory
                    .entries(self.shown)
                    .first()
                    .map(|(id, _)| id.clone())
            });
        }
    }
    fn has_controls(&self) -> bool {
        self.choices[1..].contains(&true) || self.inventory.entries(Plot::Cpu).len() > 1
    }
    fn strip_key(&self) -> ([bool; CHOICES.len()], TabStyle, bool) {
        (self.choices, self.tab_style, self.has_controls())
    }
}

impl Preview {
    // Keep the resource buttons mounted while only their device list changes.
    // A system motion change must leave an open drop-down and its focus intact.
    fn source(&self, state: &AppState, f: &Fonts) -> View {
        let (key, preview, state, f) = (self.clone(), self.clone(), state.clone(), f.clone());
        Box::new(
            Rebuilder::new(
                revision_of(move || {
                    let mix = key.0.borrow();
                    (
                        mix.has_controls(),
                        mix.selected,
                        mix.inventory.versions[mix.selected as usize],
                        mix.selected == Plot::Network && mix.compact_source,
                    )
                }),
                move || {
                    if !preview.0.borrow().has_controls() {
                        return Box::new(agg_gui::Spacer::new()) as View;
                    }
                    if let Some(menu) = build(&state, &f, &preview) {
                        return menu;
                    }
                    let mix = preview.0.borrow();
                    let caption = mix.source_caption(&f);
                    Box::new(
                        label(&f, caption, 13.)
                            .with_name("preview-source")
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_align(agg_gui::LabelAlign::Right)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(caption)
                            .with_color(caption_color(&current_visuals())),
                    )
                },
            )
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::CENTER),
        )
    }

    pub(in crate::ui::pages::settings) fn controls(&self, s: &AppState, f: &Fonts) -> View {
        let source = self.source(s, f);
        let version = self.clone();
        let (state, f, preview) = (s.clone(), f.clone(), self.clone());
        let strip = Rebuilder::new(
            revision_of(move || version.0.borrow().strip_key()),
            move || {
                let (choices, style, visible) = preview.0.borrow().strip_key();
                if !visible {
                    return Box::new(FlexRow::new()) as View;
                }
                let mut tabs = FlexRow::new().with_gap(2.);
                for (plot, title, id, icon) in CHOICES {
                    if !choices[plot as usize] {
                        continue;
                    }
                    let (click, s) = (preview.clone(), state.clone());
                    let button = if style == TabStyle::Icons {
                        Button::new(icon.to_string(), f.ui.clone())
                            .with_tooltip(f.tr(title))
                            .with_min_size(agg_gui::Size::new(27., 24.))
                            .with_font_size(15.)
                    } else {
                        Button::new(f.tr(title), f.ui.clone()).with_font_size(12.)
                    };
                    let button = if style == TabStyle::Full {
                        button
                    } else {
                        button.with_compact()
                    };
                    tabs = tabs.add(Box::new(
                        button
                            .with_ghost()
                            .with_active_fn(|| false)
                            .with_name(id)
                            .on_click(move || {
                                let mut mix = click.0.borrow_mut();
                                mix.select_tab(&s, plot);
                                agg_gui::animation::request_draw();
                            }),
                    ));
                }
                let (active, prefs) = (preview.clone(), state.clone());
                nav::live_tabs(
                    tabs,
                    move || {
                        let selected = active.0.borrow().selected as usize;
                        let index = choices[..selected].iter().filter(|&&on| on).count();
                        (index, prefs.settings().motion)
                    },
                    preview.0.borrow().tabs.clone(),
                    "preview-marker",
                )
            },
        )
        .with_v_anchor(VAnchor::CENTER);
        Box::new(
            row()
                .with_gap(5.)
                .with_v_anchor(VAnchor::CENTER)
                .add_flex(source, 1.)
                .add(Box::new(strip)),
        )
    }
}

fn build(s: &AppState, f: &Fonts, preview: &Preview) -> Option<View> {
    let mix = preview.0.borrow();
    let plot = mix.selected;
    let entries = mix.inventory.entries(plot);
    if entries.len() < 2 {
        return None;
    }
    let selected = entries
        .iter()
        .position(|(id, _)| Some(id.as_str()) == mix.selected_id())
        .unwrap_or_default();
    let ids = entries.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
    let labels = entries
        .iter()
        .map(|(id, name)| {
            if plot == Plot::Disk {
                return mix.inventory.disks.caption(f, id, name);
            }
            if plot == Plot::Gpu {
                return mix.inventory.gpus.caption(f, id, name);
            }
            if plot == Plot::Cpu {
                return cpu::caption(f, id, name);
            }
            if plot == Plot::Memory {
                return f.tr(name).to_owned();
            }
            if matches!(plot, Plot::Energy | Plot::Thermals) {
                return match id.strip_prefix("sensor:") {
                    Some(key) if name.is_empty() || name == key => key.to_owned(),
                    Some(key) => format!("{name} · {key}"),
                    None => f.tr(name).to_owned(),
                };
            }
            let (metric, id) = if plot == Plot::Network {
                id.split_once(':').unwrap_or(("", id.as_str()))
            } else {
                ("", id.as_str())
            };
            let adapter = if id == name || name.is_empty() {
                id.to_owned()
            } else {
                format!("{name} · {id}")
            };
            let title = match metric {
                "size" => "Average packet size",
                "errors" => "Interface errors/s",
                "drops" => "Local drops/s",
                "multicast" => "Multicast packets/s",
                _ => return adapter,
            };
            format!("{} · {adapter}", f.tr(title))
        })
        .collect::<Vec<_>>();
    // Put the adapter in the compact caption too. Full identifiers stay
    // available in the item tooltip even on the narrowest Settings page.
    let mut captions = labels.clone();
    if plot == Plot::Network && mix.compact_source {
        for ((key, name), caption) in entries.iter().zip(&mut captions) {
            if let Some((metric, id)) = key.split_once(':') {
                let title = match metric {
                    "size" => "Packets",
                    "errors" => "Errors/s",
                    "drops" => "Drops/s",
                    "multicast" => "Multicast",
                    _ => continue,
                };
                let adapter = if name.is_empty()
                    || entries
                        .iter()
                        .filter(|(k, n)| {
                            k.split_once(':').is_some_and(|(kind, _)| kind == metric) && n == name
                        })
                        .count()
                        > 1
                {
                    id
                } else {
                    name
                };
                *caption = format!("{} · {adapter}", f.tr(title));
            }
        }
    }
    let state = s.clone();
    let target = preview.clone();
    let menu = ComboBox::new(captions, selected, f.ui.clone())
        .with_item_tooltips(labels)
        .with_font_size(12.)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER)
        .with_name(if plot == Plot::Disk && mix.inventory.disks.single {
            "preview-disk-metric"
        } else {
            "preview-device"
        })
        .on_change(move |i| {
            let Some(id) = ids.get(i) else { return };
            let mut mix = target.0.borrow_mut();
            if mix.selected != plot {
                return;
            }
            mix.selected_ids[plot as usize] = Some(id.clone());
            mix.remember(&state);
            mix.transition(state.settings().motion);
            agg_gui::animation::request_draw();
        });
    Some(Box::new(menu))
}

pub(super) fn available(state: &AppState, inventory: &Inventory) -> [bool; CHOICES.len()] {
    let Some(data) = state.telemetry() else {
        return CHOICES.map(|(plot, ..)| plot == Plot::Cpu);
    };
    let m = data.machine();
    let memory = data.latest().is_some_and(|s| s.memory.used.is_value())
        || m.memory.total.is_value()
        || data
            .history()
            .get(&SeriesId::MemoryUsed)
            .is_some_and(|h| h.values().next().is_some());
    CHOICES.map(|(plot, ..)| match plot {
        Plot::Cpu => true,
        Plot::Energy | Plot::Thermals | Plot::Npu => !inventory.entries(plot).is_empty(),
        Plot::Memory => memory,
        Plot::Disk => !m.disks.is_empty(),
        Plot::Network => !m.networks.is_empty(),
        Plot::Gpu => !m.gpus.is_empty(),
    })
}
