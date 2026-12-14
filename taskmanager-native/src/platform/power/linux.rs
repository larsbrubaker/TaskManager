//! One kernel snapshot per supply.
use super::*;
use std::path::Path;
pub(super) fn read(dir: &Path) -> PowerSample {
    let Ok(entries) = dir.read_dir() else {
        return PowerSample::default();
    };
    taskmanager_core::platform::parse::power::linux_power(entries.map(|e| {
        e.and_then(|e| std::fs::read_to_string(e.path().join("uevent")))
            .ok()
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::{telemetry::PowerSource, Reading};
    fn put(root: &Path, name: &str, fields: &[&str]) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).expect("fixture");
        let text = fields
            .iter()
            .map(|f| format!("POWER_SUPPLY_{f}\n"))
            .collect::<String>();
        std::fs::write(dir.join("uevent"), text).expect("uevent");
    }
    #[test]
    fn ignores_peripherals_and_weights_batteries_by_energy() {
        let d = tempfile::tempdir().expect("tempdir");
        let r = d.path();
        put(r, "mouse", &["TYPE=Battery", "SCOPE=Device", "CAPACITY=42"]);
        assert_eq!(read(r).battery_pct, Reading::Unsupported);
        put(
            r,
            "bat0",
            &[
                "TYPE=Battery",
                "STATUS=Discharging",
                "ENERGY_NOW=0",
                "ENERGY_FULL=100",
            ],
        );
        assert_eq!(read(r).source, Reading::Value(PowerSource::Battery));
        assert_eq!(read(r).battery_pct, Reading::Value(0.));
        put(
            r,
            "bat1",
            &["TYPE=Battery", "ENERGY_NOW=300", "ENERGY_FULL=300"],
        );
        put(r, "dock", &["TYPE=USB_PD", "ONLINE=1"]);
        assert_eq!(read(r).battery_pct, Reading::Value(75.));
        assert_eq!(read(r).source, Reading::Value(PowerSource::Ac));
        put(r, "bat1", &["TYPE=Battery", "CAPACITY=81"]);
        assert_eq!(read(r).battery_pct, Reading::Unavailable);
    }
    #[test]
    fn missing_supply_and_invalid_charge_are_gaps() {
        let d = tempfile::tempdir().expect("tempdir");
        let r = d.path();
        assert_eq!(read(&r.join("missing")).battery_pct, Reading::Unavailable);
        put(
            r,
            "bat",
            &[
                "TYPE=Battery",
                "CAPACITY=101",
                "CHARGE_FULL=0",
                "CHARGE_NOW=0",
            ],
        );
        assert_eq!(read(r).battery_pct, Reading::Unavailable);
        put(
            r,
            "bat",
            &["TYPE=Battery", "CHARGE_FULL=2500", "CHARGE_NOW=1000"],
        );
        assert_eq!(read(r).battery_pct, Reading::Value(40.));
        put(r, "bat", &["TYPE=Battery", "CAPACITY=85"]);
        assert_eq!(read(r).battery_pct, Reading::Value(85.));
    }
}
