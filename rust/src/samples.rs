use anyhow::{Result, bail};
pub const CASES: [&str; 7] = ["sample", "zero", "nine", "ten", "high", "max", "missing"];
pub fn sample(key: &str, case: &str) -> Result<Option<i32>> {
    if case == "missing" {
        return Ok(None);
    }
    let edge = case == "max";
    let base = key
        .strip_suffix(".whole")
        .or_else(|| key.strip_suffix(".tenths"))
        .unwrap_or(key);
    let value = match base {
        "time.hour" => {
            if edge {
                23
            } else if case == "zero" {
                0
            } else {
                21
            }
        }
        "time.minute" => {
            if edge {
                59
            } else if case == "zero" {
                5
            } else {
                47
            }
        }
        "weather.temperature_c" => {
            if edge {
                -25
            } else {
                7
            }
        }
        k if k.ends_with("_percent") => match case {
            "zero" => 0,
            "nine" => 9,
            "ten" => 10,
            "high" => 99,
            "max" => 100,
            _ => match k {
                "cpu.load_percent" => 42,
                "gpu.load_percent" => 67,
                "ram.load_percent" => 58,
                "weather.humidity_percent" => 82,
                _ => 71,
            },
        },
        _ if case == "zero" => 0,
        _ if key.ends_with(".tenths") => {
            if edge {
                9
            } else {
                4
            }
        }
        "cpu.temperature_c" => 54,
        "gpu.temperature_c" => 48,
        "system_disk.temperature_c" => 37,
        "cpu.clock_mhz" => 5100,
        "gpu.clock_mhz" => 2240,
        "gpu.memory_clock_mhz" => 15000,
        "cpu.power_w" => 65,
        "gpu.power_w" => 165,
        "gpu.memory_free_gib" => 8,
        "gpu.memory_total_gib" => 16,
        "ram.total_gib" => 64,
        "cpu.fan_rpm" => 1250,
        "gpu.memory_used_gib" => {
            if edge {
                16
            } else {
                8
            }
        }
        "ram.used_gib" => {
            if edge {
                64
            } else {
                39
            }
        }
        "ram.available_gib" => {
            if edge {
                0
            } else {
                24
            }
        }
        "system_volume.used_gib" => {
            if edge {
                4095
            } else {
                656
            }
        }
        "system_volume.total_gib" => {
            if edge {
                4096
            } else {
                930
            }
        }
        "system_volume.available_gib" => {
            if edge {
                1
            } else {
                274
            }
        }
        "network.download_mbps" => {
            if edge {
                2500
            } else {
                12
            }
        }
        "network.upload_mbps" => {
            if edge {
                2500
            } else {
                3
            }
        }
        "weather.wind_mps" => 3,
        "time.year" => 2026,
        "time.month" => 12,
        "time.day" => 29,
        "time.second" => 43,
        "cpu.clock_average_mhz" => 4700,
        "cpu.clock_core_count" => 20,
        "gpu.memory_reserved_gib" => 1,
        "system_disk.number" => 1,
        "network.received_gib" => 16,
        "network.sent_gib" => 3,
        "weather.age_minutes" => 2,
        "fps.fps" => 144,
        "power.total_w" => 230,
        _ if key.ends_with("_rpm") => 1250,
        _ if key.ends_with("_c") => 42,
        _ if key.starts_with("custom") => 55,
        _ => bail!("no sample for {key}"),
    };
    Ok(Some(value))
}
pub fn datetime(format: &[u8], case: &str) -> String {
    let (hour, minute) = match case {
        "zero" => ("00", "05"),
        "max" => ("23", "59"),
        _ => ("21", "47"),
    };
    format_clock(format, ["2026", "11", "09", hour, minute, "08"])
}

fn format_clock(format: &[u8], fields: [&str; 6]) -> String {
    let mut result = String::new();
    for &c in format.iter().take_while(|&&b| b != 0) {
        match c {
            b'1'..=b'6' => result.push_str(fields[(c - b'1') as usize]),
            _ => result.push(c as char),
        }
    }
    result
}

pub fn photo_clock(format: &[u8], date: &str, time: &str) -> Option<String> {
    let mut fields = [""; 6];
    for (field, part) in fields[..3].iter_mut().zip(date.split('-')) {
        *field = part;
    }
    for (field, part) in fields[3..].iter_mut().zip(time.split(':')) {
        *field = part;
    }
    for &c in format.iter().take_while(|&&c| c != 0) {
        if (b'1'..=b'6').contains(&c) {
            let part = fields[(c - b'1') as usize];
            if part.len() != if c == b'1' { 4 } else { 2 }
                || !part.bytes().all(|v| v.is_ascii_digit())
            {
                return None;
            }
        }
    }
    Some(format_clock(format, fields))
}

pub fn formatted(n: f64, [unit, part]: [u8; 2]) -> f64 {
    let x = match unit {
        1 => n / 1000.,
        2 => n / 8.,
        3 => n * 1.8 + 32.,
        4 => n / 1024.,
        5 => n * 3.6,
        _ => n,
    };
    match part {
        1 => ((x * 10.).round() / 10.).trunc(),
        2 => (x.abs() * 10.).round() % 10.,
        _ => x.round(),
    }
}
