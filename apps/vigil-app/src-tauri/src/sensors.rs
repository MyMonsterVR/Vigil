use serde::Serialize;
use vigil_core::Totals;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unit {
    Celsius,
    Watts,
    Rpm,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Cpu,
    Gpu,
    Disk,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sensor {
    part: Part,
    group: String,
    name: &'static str,
    unit: Unit,
    now: f32,
    low: f32,
    high: f32,
}

fn read(totals: &Totals, cpu: &str) -> Vec<(Part, String, &'static str, Unit, f32)> {
    let mut found = Vec::new();
    let mut put = |part, group: &str, name, unit, value: Option<f32>| {
        if let Some(value) = value {
            found.push((part, group.to_string(), name, unit, value));
        }
    };
    put(
        Part::Cpu,
        cpu,
        "Temperature",
        Unit::Celsius,
        totals.cpu_temp,
    );
    put(Part::Cpu, cpu, "Power", Unit::Watts, totals.cpu_watts);
    for gpu in &totals.gpus {
        put(Part::Gpu, &gpu.name, "Temperature", Unit::Celsius, gpu.temp);
        put(
            Part::Gpu,
            &gpu.name,
            "Hot spot",
            Unit::Celsius,
            gpu.hot_spot,
        );
        put(
            Part::Gpu,
            &gpu.name,
            "Memory temperature",
            Unit::Celsius,
            gpu.mem_temp,
        );
        put(Part::Gpu, &gpu.name, "Power", Unit::Watts, gpu.watts);
        put(
            Part::Gpu,
            &gpu.name,
            "Fan",
            Unit::Rpm,
            gpu.fan_rpm.map(|v| v as f32),
        );
    }
    for disk in &totals.disks {
        let group = format!("{} {}", disk.letters, disk.name);
        put(
            Part::Disk,
            group.trim(),
            "Temperature",
            Unit::Celsius,
            disk.temp,
        );
    }
    found
}

pub fn update(sensors: &mut Vec<Sensor>, totals: &Totals, cpu: &str) {
    let old = std::mem::take(sensors);
    *sensors = read(totals, cpu)
        .into_iter()
        .map(|(part, group, name, unit, now)| {
            let before = old.iter().find(|s| s.group == group && s.name == name);
            Sensor {
                low: before.map_or(now, |s| s.low.min(now)),
                high: before.map_or(now, |s| s.high.max(now)),
                part,
                group,
                name,
                unit,
                now,
            }
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_extremes_and_drops_missing_sensors() {
        let mut sensors = Vec::new();
        for temp in [50.0, 70.0, 60.0] {
            let totals = Totals {
                cpu_temp: Some(temp),
                ..Default::default()
            };
            update(&mut sensors, &totals, "CPU");
        }
        assert_eq!(
            (sensors[0].now, sensors[0].low, sensors[0].high),
            (60.0, 50.0, 70.0)
        );
        update(&mut sensors, &Totals::default(), "CPU");
        assert!(sensors.is_empty());
    }
}
