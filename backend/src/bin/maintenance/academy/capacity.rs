//! Host and Docker may share limits, as may several installation directories.
use serde::Deserialize;
use serde_json::{Value, json};
const GIB: u128 = 1 << 30;

#[derive(Deserialize)]
struct Measurements {
    cores: [u64; 2],
    memory: [u64; 2],
    quota: String,
    disks: Option<[(String, String); 4]>,
}

fn pools(disks: [(String, String); 4], quota: u128) -> Option<Vec<Value>> {
    let mut pools: Vec<(u64, Vec<&str>, u128, u128)> = Vec::new();
    let requirements = [
        ("runtime", 2 * GIB),
        ("data", quota),
        ("backup", quota.checked_add(2 * GIB)?),
        ("docker", 6 * GIB),
    ];
    for ((device, free), (area, needed)) in disks.into_iter().zip(requirements) {
        let id = device.parse::<u64>().ok()?;
        let available = free.parse::<u128>().ok()?;
        if let Some((_, areas, minimum, total)) = pools.iter_mut().find(|p| p.0 == id) {
            areas.push(area);
            *minimum = (*minimum).min(available);
            *total = total.checked_add(needed)?;
        } else {
            pools.push((id, vec![area], available, needed));
        }
    }
    Some(pools.into_iter().map(|(_,areas,available,required)|json!({
        "areas":areas,"available_bytes":available.to_string(),"required_bytes":required.to_string(),
        "sufficient":available>=required
    })).collect())
}

pub(super) fn plan(bytes: &[u8]) -> Option<Value> {
    let facts: Measurements = serde_json::from_slice(bytes).ok()?;
    let cpu = facts.cores.into_iter().min()?;
    let ram = u128::from(facts.memory.into_iter().min()?);
    let minimum = 7 * GIB / 2;
    let disk = match facts
        .disks
        .and_then(|d| pools(d, facts.quota.parse().ok()?))
    {
        Some(filesystems) => {
            json!({"ok":filesystems.iter().all(|p|p["sufficient"]==true),"filesystems":filesystems})
        }
        None => json!({"ok":false}),
    };
    Some(json!({
        "cpu":{"ok":cpu>=2,"available":cpu,"minimum":2},
        "ram":{"ok":ram>=minimum,"available_bytes":ram.to_string(),"required_bytes":minimum.to_string()},
        "disk":disk
    }))
}
