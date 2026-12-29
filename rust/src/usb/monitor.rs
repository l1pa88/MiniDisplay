use super::*;
impl App {
    pub(super) fn monitor_click(&mut self, x: i32, y: i32) -> Result<()> {
        if (96..138).contains(&y) && (24..824).contains(&x) {
            self.monitor = 1 + ((x - 24) / 200) as usize;
        }
        if self.monitor == 4 && (548..595).contains(&y) && (24..524).contains(&x) {
            let (file, body) = if x < 274 {
                ("Monitoring.json", sensors::DEFAULT_CONFIG)
            } else {
                ("External.json", r#"{}"#)
            };
            let path = self.root.join(file);
            if !path.exists() {
                use std::io::Write;
                std::fs::File::create_new(&path)?.write_all(body.as_bytes())?;
            }
            std::process::Command::new("notepad.exe")
                .arg(path)
                .spawn()?;
        }
        Ok(())
    }
    pub(super) fn monitor_paint(&self, c: &Canvas, st: &State) {
        for (i, t) in ["Система", "Температуры", "Вентиляторы", "Источники"]
            .iter()
            .enumerate()
        {
            c.button(24 + i as i32 * 200, 96, 190, t, self.monitor == i + 1);
        }
        let v = &st.values;
        let mut rows = Vec::new();
        for &(k, l) in editor::SOURCES {
            let mut label = l.to_string();
            let show = match self.monitor {
                1 => matches!(
                    k,
                    "cpu.load_percent"
                        | "cpu.temperature_c"
                        | "cpu.clock_mhz"
                        | "gpu.load_percent"
                        | "gpu.temperature_c"
                        | "gpu.clock_mhz"
                        | "cpu.power_w"
                        | "gpu.power_w"
                        | "power.total_w"
                        | "fps.fps"
                        | "ram.load_percent"
                        | "gpu.vram_percent"
                        | "network.download_mbps"
                        | "network.upload_mbps"
                        | "system_disk.active_percent"
                        | "gpu.memory_used_gib"
                ),
                2 => {
                    if let Some(d) = k
                        .strip_suffix(".temperature_c")
                        .filter(|d| d.starts_with("disk"))
                        && let Some(model) = v[format!("{d}.model")].as_str()
                    {
                        label = format!("{} · {model}", &d[4..]);
                    }
                    k.starts_with("board.") && k.ends_with("_c")
                        || k.starts_with("disk")
                        || matches!(
                            k,
                            "cpu.temperature_c" | "gpu.temperature_c" | "system_disk.temperature_c"
                        )
                }
                3 => k.ends_with("_rpm") || k == "gpu.fan_percent",
                _ => {
                    if let Some(d) = k.strip_suffix(".value") {
                        label = format!(
                            "{} · {}",
                            &d[6..],
                            v[format!("{d}.label")].as_str().unwrap_or("—")
                        );
                    }
                    k.starts_with("custom")
                }
            };
            if show {
                rows.push((k, label));
            }
        }
        let half = rows.len().div_ceil(2);
        for (i, (key, label)) in rows.iter().enumerate() {
            let x = 24 + (i / half) as i32 * 454;
            let y = 153 + (i % half) as i32 * 46;
            c.panel(x, y, 442, 42, 10, PANEL);
            c.text(x + 13, y, 327, 26, label, 15, WHITE, 0);
            c.text(x + 13, y + 21, 333, 19, key, 12, MUTED, 0);
            let val = v[*key]
                .as_f64()
                .map(|n| {
                    if n.fract() == 0. {
                        format!("{n:.0}")
                    } else {
                        format!("{n:.1}")
                    }
                })
                .unwrap_or("—".into());
            c.text(x + 330, y, 98, 42, &val, 19, GREEN, DT_RIGHT);
        }
        let hint=match self.monitor{
1=>format!("DXGI Present   ·   PID {}   ·   Автовыбор самого активного потока или fps_pid в настройках",v["fps.pid"].as_u64().unwrap_or(0)),
2=>"Температура в °C   ·   Номера NVMe соответствуют дискам Windows   ·   Обновление каждые 30 с".into(),
3=>"Каналы контроллера платы   ·   0 — нет импульсов   ·   Прочерк — данные недоступны".into(),
_=>{c.button(24,548,240,"Настроить источники",true);c.button(274,548,240,"Внешние данные",false);
c.text(24,450,890,30,"source — код датчика или external.a из External.json. Пример данных   { \"a\": 42 }",16,WHITE,0);
c.text(24,483,890,30,"Значение × scale + offset. Границы min и max задают диапазон шкалы. Изменения применяются после сохранения.",14,MUTED,0);
"Шесть источников   ·   Для каждого доступны число и шкала в процентах".into()}
};
        let error = st.notice.starts_with("Датчики");
        c.text(
            24,
            600,
            895,
            34,
            if error { &st.notice } else { &hint },
            15,
            if error { RED } else { MUTED },
            0,
        );
    }
}
