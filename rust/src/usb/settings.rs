use super::*;
use std::os::windows::process::CommandExt;

fn task(enabled: Option<bool>) -> Result<bool> {
    let action = match enabled {
        Some(true) => "$t|Enable-ScheduledTask|Out-Null;",
        Some(false) => "$t|Disable-ScheduledTask|Out-Null;",
        None => "",
    };
    let script = format!(
        "$ErrorActionPreference='Stop';$t=Get-ScheduledTask -TaskPath '\\' -TaskName MiniDisplay;if($t.Actions.Count -ne 1 -or $t.Actions[0].Execute -ne $env:MD_APP){{throw 'task mismatch'}};{action}(Get-ScheduledTask -TaskPath '\\' -TaskName MiniDisplay).Settings.Enabled"
    );
    let exe = PathBuf::from(std::env::var_os("SystemRoot").context("Windows")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let result = std::process::Command::new(exe)
        .env("MD_APP", std::env::current_exe()?)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x08000000)
        .output()?;
    ensure!(
        result.status.success(),
        "Не удалось проверить задачу MiniDisplay"
    );
    match String::from_utf8_lossy(&result.stdout).trim() {
        "True" => Ok(true),
        "False" => Ok(false),
        _ => anyhow::bail!("Нет данных планировщика"),
    }
}
pub(super) struct Location {
    fields: [String; 3],
    focus: Option<usize>,
    replace: bool,
    enabled: bool,
    msg: String,
}
impl Location {
    pub(super) fn new(v: &Value) -> Self {
        Self {
            fields: [
                v["Location"].as_str().unwrap_or("").into(),
                v["Latitude"]
                    .as_f64()
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                v["Longitude"]
                    .as_f64()
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
            ],
            focus: None,
            replace: false,
            enabled: v["Enabled"] == true,
            msg: String::new(),
        }
    }
    pub(super) fn key(&mut self, wp: usize) {
        let Some(i) = self.focus else { return };
        if wp == 9 {
            self.focus = Some((i + 1) % 3);
            self.replace = true;
            return;
        }
        let t = &mut self.fields[i];
        if wp == 8 {
            if self.replace {
                t.clear()
            } else {
                t.pop();
            }
        } else if let Some(ch) = char::from_u32(wp as u32)
            .filter(|c| !c.is_control() && (i == 0 || c.is_ascii_digit() || ".,-".contains(*c)))
        {
            if self.replace {
                t.clear()
            }
            if t.chars().count() < if i == 0 { 22 } else { 10 } {
                t.push(ch)
            }
        } else {
            return;
        }
        self.replace = false;
        self.msg.clear();
    }
    fn config(&self) -> Result<Value> {
        let num = |idx: usize| {
            self.fields[idx]
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
        };
        let (lat, lon) = (num(1), num(2));
        ensure!(
            !self.enabled
                || (!self.fields[0].trim().is_empty()
                    && lat.is_some_and(|x| x.abs() <= 90.)
                    && lon.is_some_and(|x| x.abs() <= 180.)),
            "Введите город, широту ±90 и долготу ±180"
        );
        Ok(
            json!({"Enabled":self.enabled,"Location":self.fields[0].trim(),"Latitude":lat,"Longitude":lon}),
        )
    }
    fn paint(&self, c: &Canvas) {
        c.text(48, 366, 205, 36, "Погода", 19, WHITE, 0);
        c.button(
            276,
            365,
            174,
            if self.enabled {
                "Включена"
            } else {
                "Выключена"
            },
            self.enabled,
        );
        for (i, (x, w, label)) in [
            (48, 162, "Город"),
            (218, 110, "Широта"),
            (336, 114, "Долгота"),
        ]
        .into_iter()
        .enumerate()
        {
            c.text(x, 408, w, 25, label, 14, MUTED, 0);
            c.panel(x, 434, w, 36, 6, SOFT);
            let t = &self.fields[i];
            let val = if self.focus == Some(i) {
                if self.replace {
                    format!("[{t}]")
                } else {
                    format!("{t}│")
                }
            } else {
                t.clone()
            };
            c.text(
                x + 5,
                434,
                w - 10,
                36,
                &val,
                15,
                if self.focus == Some(i) { GREEN } else { WHITE },
                0,
            );
        }
        c.button(48, 484, 402, "Сохранить погоду", false);
        c.text(
            48,
            532,
            408,
            34,
            if self.msg.is_empty() {
                "Координаты передаются в Eris при включении."
            } else {
                &self.msg
            },
            14,
            MUTED,
            0,
        );
    }
}
#[test]
fn location_limits() {
    let mut loc =
        Location::new(&json!({"Enabled":true,"Location":"City","Latitude":90,"Longitude":180}));
    assert!(loc.config().is_ok());
    loc.fields[1] = "-90,1".into();
    assert!(loc.config().is_err());
    loc.fields[1] = "-45,5".into();
    assert_eq!(loc.config().unwrap()["Latitude"], -45.5);
    loc.fields[2] = "NaN".into();
    assert!(loc.config().is_err());
}
impl App {
    pub(super) fn startup(&self, change: bool) {
        if self.demo {
            return;
        }
        let state = self.shared.clone();
        let mut st = state.lock().unwrap();
        if st.startup_wait {
            return;
        }
        st.startup_wait = true;
        let enable = if change { st.startup.map(|s| !s) } else { None };
        drop(st);
        thread::spawn(move || {
            let res = task(enable);
            let mut st = state.lock().unwrap();
            st.startup_wait = false;
            st.startup = res.ok();
        });
    }
    pub(super) fn options_click(&mut self, x: i32, y: i32) -> Result<()> {
        self.location.focus = None;
        if (365..406).contains(&y) && (276..450).contains(&x) {
            self.location.enabled = !self.location.enabled;
            self.location.msg.clear();
            return Ok(());
        }
        if (434..470).contains(&y) && (48..450).contains(&x) {
            self.location.focus = Some(if x < 218 {
                0
            } else if x < 336 {
                1
            } else {
                2
            });
            self.location.replace = true;
            return Ok(());
        }
        if (484..524).contains(&y) && (48..450).contains(&x) {
            let cfg = match self.location.config() {
                Ok(v) => v,
                Err(e) => {
                    self.location.msg = e.to_string();
                    return Ok(());
                }
            };
            if !self.demo {
                let path = self.root.join(CONFIG);
                let mut full = read_json(&path)?;
                full["Weather"] = cfg.clone();
                save(&path, &serde_json::to_vec_pretty(&full)?)?;
                self.tx.send(Command::Weather(cfg))?;
            }
            self.location.focus = None;
            self.location.msg = "Сохранено. Подпись города меняется в теме.".into();
            return Ok(());
        }
        if (390..482).contains(&x) || (345..391).contains(&x) {
            let sign = if x >= 413 {
                1
            } else if x < 395 {
                -1
            } else {
                return Ok(());
            };
            let (key, next) = match y {
                169..=209 => ("DimBrightness", (self.dim + sign).clamp(1, 100)),
                228..=268 => ("FadeSeconds", (self.fade + 5 * sign).clamp(0, 300)),
                _ => return Ok(()),
            };
            if !self.demo {
                let path = self.root.join(CONFIG);
                let mut cfg = read_json(&path)?;
                cfg["Display"][key] = json!(next);
                serde_json::from_value::<Display>(cfg["Display"].clone())?;
                save(&path, &serde_json::to_vec_pretty(&cfg)?)?;
                self.tx.send(Command::Refresh)?;
            }
            if key == "DimBrightness" {
                self.dim = next
            } else {
                self.fade = next
            }
        } else if (50..334).contains(&x) && (308..348).contains(&y) {
            self.startup(true)
        } else if (522..895).contains(&x) && (495..536).contains(&y) && !self.demo {
            self.tx.send(Command::Reconnect)?;
        }
        Ok(())
    }
    pub(super) fn options_paint(&self, c: &Canvas, st: &State) {
        for x in [24, 480] {
            c.panel(x, 98, 440, 488, 18, PANEL);
        }
        c.text(48, 117, 374, 42, "Экран и запуск", 22, WHITE, 0);
        for (y, key, value) in [
            (169, "Яркость при простое", format!("{} %", self.dim)),
            (228, "Затухание", format!("{} с", self.fade)),
        ] {
            c.text(48, y, 205, 38, key, 16, MUTED, 0);
            c.text(244, y, 88, 38, &value, 18, WHITE, DT_RIGHT);
            c.button(348, y, 45, "−", false);
            c.button(413, y, 40, "+", false);
        }
        c.text(
            48,
            267,
            390,
            36,
            "Время до затемнения задаётся на вкладке «Обзор».",
            14,
            MUTED,
            0,
        );
        c.button(
            48,
            308,
            284,
            if self.demo {
                "Демонстрация"
            } else if st.startup_wait {
                "Проверка…"
            } else {
                match st.startup {
                    Some(true) => "Автозапуск включён",
                    Some(false) => "Автозапуск выключен",
                    None => "Проверить автозапуск",
                }
            },
            st.startup == Some(true),
        );
        self.location.paint(c);
        c.text(504, 117, 370, 42, "Работа за сеанс", 22, WHITE, 0);
        let rows = [
            (
                "Время работы",
                format!("{} ч {:02} мин", st.uptime / 3600, st.uptime / 60 % 60),
            ),
            ("Успешные обновления", st.packets.to_string()),
            ("Ошибки обновления", st.retries.to_string()),
            ("Восстановления связи", st.recovered.to_string()),
            ("Сбои датчиков, циклов", st.sensor_faults.to_string()),
            ("Яркость дисплея", format!("{} %", st.brightness)),
            (
                "Передача, UTC",
                st.last_ok.get(11..19).unwrap_or("—").into(),
            ),
        ];
        for (i, (key, val)) in rows.iter().enumerate() {
            let y = 173 + 42 * i as i32;
            c.panel(504, y, 392, 1, 0, SOFT);
            c.text(504, y, 250, 42, key, 15, MUTED, 0);
            c.text(754, y, 141, 42, val, 16, WHITE, DT_RIGHT);
        }
        c.button(522, 495, 373, "Переподключить дисплей", false);
        c.text(502, 542, 397, 32, &st.usage, 13, MUTED, DT_CENTER);
        c.text(
            25,
            597,
            892,
            37,
            if !st.error.is_empty() {
                &st.error
            } else if !st.last_failure.is_empty() {
                &st.last_failure
            } else {
                "Диагностика сохраняется в SessionStats.json"
            },
            14,
            if st.error.is_empty() { MUTED } else { RED },
            0,
        );
    }
}
