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
    npus: Entries,
    gpus: gpu::Sources,
    disks: disk::Sources,
    networks: Entries,
    power: Entries,
    thermal: Entries,
    has_total: bool,
    generation: Option<u64>,
    versions: [u64; CHOICES.len()],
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
    fn update(&mut self, data: &TelemetryState) -> bool {
        let m = data.machine();
        let same = self.machine.as_ptr() == Arc::as_ptr(m);
        if same && self.generation == Some(data.generation()) {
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
        let memory_changed = self.comparisons != comparisons || self.activity != activity;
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
        {
            return false;
        }
        self.has_total = total;
        self.machine = Arc::downgrade(m);
        let cpu = cpu::Sources::new(data);
        let (power, thermal) = sensors::entries(m, total);
        let networks = m
            .ordered_networks()
            .into_iter()
            .map(|n| (n.id.clone(), n.name.clone()))
            .collect::<Entries>();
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
            self.memory.clear();
            if comparisons.contains(&true) || activity.contains(&true) {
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

impl Mix {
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

    pub(super) fn refresh(&mut self, data: &TelemetryState) {
        if !self.inventory.update(data) {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        for (plot, ..) in CHOICES {
            let choice = &mut self.selected_ids[plot as usize];
            if choice
                .as_ref()
                .is_some_and(|key| !self.inventory.entries(plot).iter().any(|(id, _)| id == key))
            {
                // Losing a counter should keep the same drive or adapter.
                *choice = if matches!(plot, Plot::Gpu | Plot::Disk) {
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
        self.pin_device();
        let entries = self.inventory.entries(self.shown);
        if !entries
            .iter()
            .any(|(id, _)| Some(id) == self.shown_id.as_ref())
        {
            self.shown_id = self.selected_ids[self.shown as usize]
                .clone()
                .or_else(|| entries.first().map(|(id, _)| id.clone()));
        }
    }
    pub(super) fn controls_key(&self, choices: [bool; CHOICES.len()], motion: Motion) -> u64 {
        let bits = choices.into_iter().fold(0, |v, b| v * 2 + u64::from(b));
        let flags = (bits << 1) | u64::from(self.compact);
        // A mounted underline must pick up reduced motion even during a slide.
        let tabs = ((self.inventory.versions[self.selected as usize]
            << CHOICES.len().next_power_of_two().ilog2()
            | self.selected as u64)
            << (CHOICES.len() + 1))
            | flags;
        (tabs << 8) | u64::from(motion.fps())
    }
}

pub(super) fn build(s: &AppState, f: &Fonts, preview: &Preview) -> Option<View> {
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
            if id == name || name.is_empty() {
                id.clone()
            } else {
                format!("{name} · {id}")
            }
        })
        .collect::<Vec<_>>();
    let state = s.clone();
    let target = preview.clone();
    let menu = ComboBox::new(labels.clone(), selected, f.ui.clone())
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
            mix.transition(state.settings().motion);
            agg_gui::animation::request_draw();
        });
    Some(Box::new(menu))
}
