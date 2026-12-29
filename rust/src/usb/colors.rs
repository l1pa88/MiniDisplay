use super::*;
impl Editor {
    fn color_offset(&self) -> usize {
        match self.row()[0] {
            0x93 => 15,
            0x8b => [14, 12, 16][self.part],
            _ => 12,
        }
    }
    pub(super) fn apply_color(&mut self, c: u32) {
        let pos = self.color_offset();
        let r = self.row_mut();
        let cv = |shift: u32, max: u32| (((c >> shift) & 255) * max + 127) / 255;
        let packed = ((cv(16, 31) << 11) | (cv(8, 63) << 5) | cv(0, 31)) as u16;
        r[pos..pos + 2].copy_from_slice(&packed.to_be_bytes());
        if r[0] == 0x8b {
            if pos == 12 {
                r[61] = 0;
            }
            if pos == 16 {
                r[11] = 1;
                r[63] = 0;
            }
        }
    }
    pub(super) fn palette(&mut self, x: i32) {
        self.apply_color(match (x - 654) / 23 {
            9 => 0x354259,
            10.. => 0,
            n => COLORS[n as usize],
        })
    }
    pub(super) fn colors(&self, c: &Canvas) {
        let pos = self.color_offset();
        let r = self.row();
        let [red, g, b] = rgb(u16::from_be_bytes([r[pos], r[pos + 1]]) as usize);
        c.panel(654, 399, 139, 31, 9, SOFT);
        c.panel(
            660,
            405,
            20,
            20,
            5,
            ((red as u32) << 16) | ((g as u32) << 8) | b as u32,
        );
        let text = if let Some(s) = &self.hex {
            format!("#{s}│")
        } else {
            format!("#{red:02X}{g:02X}{b:02X}")
        };
        c.text(684, 399, 106, 31, &text, 15, WHITE, DT_CENTER);
        if self.hex.is_some() {
            outline(c, 654, 399, 139, 31, GREEN);
        }
        c.panel(
            799,
            399,
            111,
            31,
            9,
            if self.dropper { GREEN } else { SOFT },
        );
        c.text(
            799,
            399,
            111,
            31,
            if self.hex.is_some() {
                "Готово"
            } else if self.dropper {
                "Отмена"
            } else {
                "Пипетка"
            },
            14,
            if self.dropper { BG } else { GREEN },
            DT_CENTER,
        );
        for (i, color) in COLORS.iter().chain([0x354259, 0].iter()).enumerate() {
            c.panel(654 + i as i32 * 23, 435, 20, 20, 20, *color);
        }
    }
    pub(super) fn color_event(&mut self, msg: u32, wp: usize, x: i32, y: i32) -> Result<bool> {
        let click = msg == WM_LBUTTONDOWN;
        let key = if msg == WM_KEYDOWN { wp as u16 } else { 0 };
        let control = click && (399..431).contains(&y) && (654..911).contains(&x);
        if self.dropper {
            if click || key == VK_ESCAPE {
                self.dropper = false;
                if click && (LEFT..LEFT + 600).contains(&x) && (TOP..TOP + 400).contains(&y) {
                    let i = 3 * self.view.pixel(x, y);
                    let p = self.pixels.get(i..i + 3).context("Холст недоступен")?;
                    let color = u32::from_be_bytes([0, p[0], p[1], p[2]]);
                    let old = self.draft.clone();
                    self.apply_color(color);
                    self.remember(old);
                }
            }
            return Ok(true);
        }
        if let Some(text) = &mut self.hex {
            if key == VK_ESCAPE {
                self.hex = None;
                return Ok(true);
            }
            if msg == WM_CHAR {
                if wp == 8 {
                    text.pop();
                } else if let Some(ch) =
                    char::from_u32(wp as u32).filter(|c| c.is_ascii_hexdigit() && text.len() < 6)
                {
                    text.push(ch.to_ascii_uppercase());
                }
                return Ok(true);
            }
            if key == VK_RETURN || click {
                if control && x < 799 {
                    return Ok(true);
                }
                if text.len() == 6 {
                    let value = u32::from_str_radix(text, 16)?;
                    let old = self.draft.clone();
                    self.apply_color(value);
                    self.remember(old);
                } else if key == VK_RETURN || control {
                    self.message = "Введите шесть цифр HEX".into();
                    return Ok(true);
                }
                self.hex = None;
                return Ok(!click || control);
            }
            return Ok(true);
        }
        if control {
            self.message.clear();
            if x < 799 {
                self.hex = Some(String::new())
            } else {
                self.dropper = true;
            }
            return Ok(true);
        }
        Ok(false)
    }
}
