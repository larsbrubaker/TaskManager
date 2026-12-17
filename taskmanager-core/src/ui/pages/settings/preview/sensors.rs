//! The aggregate and individual instruments use separate keys, even if a
//! sensor is itself named "hotspot". Only measured system power gets a total.
use super::*;
use crate::{telemetry::SensorKind, ui::instruments::TraceGraph, MachineInfo};
use picker::Entries;

pub(super) fn entries(m: &MachineInfo, total: bool) -> (Entries, Entries) {
    let mut power = Vec::new();
    let mut thermal = Vec::new();
    if total {
        power.push(("total".into(), "System power".into()));
    }
    if m.sensors.iter().any(|s| s.kind == SensorKind::Temperature) {
        thermal.push(("hotspot".into(), "Hotspot".into()));
    }
    // Put fans next to the overview, as in Performance.
    for sensor in m.sensors.iter().filter(|s| s.kind == SensorKind::Fan) {
        thermal.push((format!("sensor:{}", sensor.id), sensor.name.clone()));
    }
    for sensor in &m.sensors {
        let list = match sensor.kind {
            SensorKind::Power if !total || sensor.id != "system/power" => &mut power,
            SensorKind::Temperature => &mut thermal,
            _ => continue,
        };
        list.push((format!("sensor:{}", sensor.id), sensor.name.clone()));
    }
    (power, thermal)
}

pub(super) struct PlotData {
    pub channel: Channel,
    pub title: &'static str,
    pub key: &'static str,
    pub graph: TraceGraph,
    pub value: String,
}

pub(super) fn plot(
    data: &TelemetryState,
    f: &Fonts,
    prefs: Settings,
    mix: &Mix,
) -> Option<PlotData> {
    let (id, kind) = match mix.shown_id.as_deref()? {
        "total" => (SeriesId::SystemPower, SensorKind::Power),
        "hotspot" => (SeriesId::Hotspot, SensorKind::Temperature),
        key => {
            let id = key.strip_prefix("sensor:")?;
            let sensor = data.machine().sensor(id)?;
            (SeriesId::Sensor(id.into()), sensor.kind)
        }
    };
    let history = data.history().get(&id);
    let base = |channel| {
        TraceGraph::new(channel)
            .styled(prefs)
            .sampled(data.sampled_at)
            .on_dark_panel()
    };
    let (channel, title, key, graph) = match kind {
        SensorKind::Power => {
            let old = devices::power_ceiling(data, &id, prefs, true);
            let new = devices::power_ceiling(data, &id, prefs, false);
            let graph = base(Channel::Energy).watt_axes(f, old, new).with_scale(
                Channel::Energy,
                history,
                old,
                new,
            );
            (Channel::Energy, "Power draw", "settings-watts", graph)
        }
        SensorKind::Temperature => {
            let graph = base(Channel::Thermals).temperature(history, Some(f), false);
            if id == SeriesId::Hotspot {
                (Channel::Thermals, "Hotspot", "settings-hotspot", graph)
            } else {
                (Channel::Thermals, "Temperature", "settings-sensor", graph)
            }
        }
        SensorKind::Fan => {
            let fan = devices::devices(data, data.latest()?, prefs)
                .into_iter()
                .find(|d| d.id == id && d.is_fan())?;
            (
                fan.channel,
                "Fan speed",
                "settings-fan",
                fan.fan_graph(data, prefs, f).on_dark_panel(),
            )
        }
        _ => return None,
    };
    let format = move |reading| {
        display(reading, |n: f32| match kind {
            SensorKind::Power => format!("{n:.2} W"),
            SensorKind::Fan => format!("{n:.0} RPM"),
            _ => crate::format::format_temperature(n.into(), prefs.temperature),
        })
    };
    let value = format(history.and_then(|h| h.latest()).unwrap_or_default());
    let graph = graph
        .inspect(f, &data.timeline, history)
        .with_readout(format);
    Some(PlotData {
        channel,
        title,
        key,
        graph,
        value,
    })
}
