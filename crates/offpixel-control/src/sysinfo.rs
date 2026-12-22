//! Load, memory and the largest processes, from the kernel's /proc.

use crate::json::obj;
use offpixel_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

/// How long to watch for CPU use.
const SAMPLE: Duration = Duration::from_millis(400);

/// Idle and total time of all cores together, and how many there are.
fn cpu_times(stat: &str) -> (u64, u64, usize) {
    let first = stat.lines().next().unwrap_or("");
    let times: Vec<u64> = first
        .split_whitespace()
        .skip(1)
        .filter_map(|n| n.parse().ok())
        .collect();
    let idle = times.iter().skip(3).take(2).sum(); // idle and iowait
    let cores = stat
        .lines()
        .filter(|l| l.starts_with("cpu") && !l.starts_with("cpu "))
        .count();
    (idle, times.iter().sum(), cores.max(1))
}

/// Name and CPU time used so far, from /proc/<pid>/stat. The name may contain spaces and brackets.
fn process(stat: &str) -> Option<(&str, u64)> {
    let (start, end) = (stat.find('(')?, stat.rfind(')')?);
    let mut fields = stat.get(end + 1..)?.split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let kernel: u64 = fields.next()?.parse().ok()?;
    Some((stat.get(start + 1..end)?, user + kernel))
}

/// A field in kB, from /proc/meminfo or /proc/<pid>/status.
fn kb(text: &str, key: &str) -> Option<u64> {
    let mut lines = text.lines().filter_map(|l| l.split_once(':'));
    let (_, value) = lines.find(|(k, _)| *k == key)?;
    value.split_whitespace().next()?.parse().ok()
}

struct Process {
    name: String,
    ticks: u64,
}

fn processes() -> BTreeMap<u32, Process> {
    let Ok(all) = fs::read_dir("/proc") else {
        return BTreeMap::new();
    };
    all.flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            let stat = read_file(&format!("/proc/{pid}/stat"));
            let (name, ticks) = process(&stat)?;
            let name = name.to_owned();
            Some((pid, Process { name, ticks }))
        })
        .collect()
}

fn read_file(path: &str) -> String {
    // Names of processes need not be valid UTF-8.
    fs::read(path).map_or(String::new(), |b| String::from_utf8_lossy(&b).into_owned())
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn read() -> Value {
    let before = processes();
    let (idle0, total0, cores) = cpu_times(&read_file("/proc/stat"));
    std::thread::sleep(SAMPLE);
    let (idle1, total1, _) = cpu_times(&read_file("/proc/stat"));
    let after = processes();

    let elapsed = total1.saturating_sub(total0).max(1) as f64;
    let idle = idle1.saturating_sub(idle0) as f64;
    let cpu = if total1 > total0 {
        100.0 * (1.0 - idle / elapsed)
    } else {
        0.0
    };

    // Name, pid, percent of one core, memory in MB.
    let mut list: Vec<(&str, u32, f64, u64)> = after
        .iter()
        .filter_map(|(pid, p)| {
            let memory = kb(&read_file(&format!("/proc/{pid}/status")), "VmRSS")?;
            let used = before
                .get(pid)
                .map_or(0, |b| p.ticks.saturating_sub(b.ticks));
            let share = round1(100.0 * cores as f64 * used as f64 / elapsed);
            Some((p.name.as_str(), *pid, share, memory / 1024))
        })
        .collect();
    let row = |&(name, pid, cpu, memory): &(&str, u32, f64, u64)| {
        obj! { "name": name, "pid": pid.to_string(), "cpu": cpu, "rssMB": memory as i64 }
    };
    list.sort_by_key(|p| std::cmp::Reverse(p.3));
    let web: u64 = list
        .iter()
        .filter(|p| p.0 == "WebAppMgr")
        .map(|p| p.3)
        .sum();
    let top: Vec<Value> = list.iter().take(12).map(row).collect();
    list.sort_by(|a, b| b.2.total_cmp(&a.2));
    let busy: Vec<Value> = list.iter().filter(|p| p.2 > 0.5).take(5).map(row).collect();

    let memory = read_file("/proc/meminfo");
    let mb = |key: &str| (kb(&memory, key).unwrap_or(0) / 1024) as i64;
    let (total, available) = (mb("MemTotal"), mb("MemAvailable"));
    let load = read_file("/proc/loadavg");
    let load: Vec<&str> = load.split_whitespace().collect();
    let (running, all) = load
        .get(3)
        .and_then(|n| n.split_once('/'))
        .and_then(|(a, b)| Some((a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)))
        .unwrap_or((1, 0));
    let uptime = read_file("/proc/uptime");
    let uptime: f64 = uptime
        .split_whitespace()
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    obj! {
        "cpuPercent": cpu.round(),
        "cores": cores as i64,
        "load": load.iter().take(3).copied().collect::<Vec<_>>(),
        "memTotalMB": total,
        "memAvailableMB": available,
        "memUsedPercent": (100.0 * (total - available) as f64 / total.max(1) as f64).round(),
        "swapTotalMB": mb("SwapTotal"),
        "swapUsedMB": mb("SwapTotal") - mb("SwapFree"),
        "procsRunning": (running - 1).max(0), // without the one that is asking
        "procsTotal": all,
        "wamMB": web as i64,
        "uptimeHours": round1(uptime / 3600.0),
        "top": top,
        "topCpu": busy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_line_and_cores() {
        let stat = "cpu  10 1 20 100 5 0 3 0 0 0\ncpu0 5 0 10 50 2 0 1 0 0 0\ncpu1 5 1 10 50 3 0 2 0 0 0\nintr 1\n";
        assert_eq!(cpu_times(stat), (105, 139, 2));
        assert_eq!(cpu_times(""), (0, 0, 1));
    }

    #[test]
    fn process_names_may_be_odd() {
        let stat = "42 (a (b) c) S 1 42 42 0 -1 4194560 100 0 0 0 7 5 0 0 20 0 1 0 100 1000 200";
        assert_eq!(process(stat), Some(("a (b) c", 12)));
        assert_eq!(process("42 (cut"), None);
        assert_eq!(process(""), None);
    }

    #[test]
    fn kilobyte_fields() {
        let text = "MemTotal:  2048000 kB\nMemFree:  10 kB\n";
        assert_eq!(kb(text, "MemFree"), Some(10));
        assert_eq!(kb(text, "Mem"), None);
        assert_eq!(kb("VmRSS:\t   1234 kB", "VmRSS"), Some(1234));
    }
}
