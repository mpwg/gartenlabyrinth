// SPDX-License-Identifier: AGPL-3.0-or-later
use serde::Deserialize;
#[derive(Deserialize, Clone)]
pub struct Layout {
    pub version: u8,
    pub design: [f32; 2],
    pub minimum: [f32; 2],
    pub margin: f32,
    pub title_y: f32,
    pub heading_y: f32,
    pub menu_y: f32,
    pub menu_width: f32,
    pub row: f32,
    pub gap: f32,
    pub card_width: f32,
    pub page_size: usize,
    pub picker_y: f32,
    pub picker_row: f32,
    pub card_height: f32,
    pub back_y: f32,
    pub small: f32,
    pub normal: f32,
    pub title: f32,
    pub heading: f32,
    pub footer: f32,
    pub help_y: f32,
    pub line: f32,
    pub stick: [f32; 2],
    pub stick_radius: f32,
    pub action: [f32; 2],
    pub button_radius: f32,
    pub hud_margin: f32,
    pub badge: f32,
    pub message_y: f32,
    pub reticle: f32,
    pub prompt_y: f32,
    pub hint_radius: f32,
    pub pause_size: f32,
    pub mouse: f32,
    pub touch: f32,
    pub pitch: f32,
    pub keyboard: f32,
    pub sizes: [[String; 2]; 4],
}
impl Layout {
    pub fn parse(b: &[u8]) -> Result<Self, String> {
        let l: Self = serde_json::from_slice(b).map_err(|e| format!("ui/layout.json: {e}"))?;
        if l.version != 1
            || l.design.iter().any(|n| *n <= 0.)
            || l.page_size == 0
            || l.stick_radius <= 0.
            || l.touch <= 0.
            || l.sizes.iter().flatten().any(String::is_empty)
        {
            return Err("ui/layout.json: Version, Größe oder Eingabefläche ungültig".into());
        }
        Ok(l)
    }
    pub fn view(&self, [x, y]: [u32; 2]) -> [f32; 3] {
        let scale = (x.max(1) as f32 / self.design[0]).min(y.max(1) as f32 / self.design[1]);
        [x as f32 / scale, y as f32 / scale, scale]
    }
}
#[derive(Default)]
pub struct Motion {
    stick: Option<(u64, [f32; 2])>,
    look: Option<(u64, [f32; 2])>,
    pub forward: f32,
    pub right: f32,
    pub turn: f32,
    pub tilt: f32,
}
impl Motion {
    // Touch positions are in the same design space as the visible controls.
    pub fn contact(&mut self, l: &Layout, id: u64, pos: Option<[f32; 2]>) {
        if self.stick.is_some_and(|(key, _)| key == id) {
            if let Some([x, y]) = pos {
                let dx = x - l.stick[0];
                let dy = l.stick[1] - y;
                let radius = l.stick_radius.max(dx.hypot(dy));
                self.forward = dy / radius;
                self.right = dx / radius;
            } else {
                self.forward = 0.;
                self.right = 0.;
                self.stick = None
            }
        } else if let Some((key, old)) = self.look
            && id == key
        {
            if let Some([x, y]) = pos {
                self.turn += (x - old[0]) * l.touch;
                self.tilt += (old[1] - y) * l.touch
            }
            self.look = pos.map(|p| (id, p))
        } else if let Some([x, y]) = pos {
            if (x - l.stick[0]).hypot(y - l.stick[1]) <= l.stick_radius && self.stick.is_none() {
                self.stick = Some((id, [x, y]));
                self.contact(l, id, pos);
            } else if self.look.is_none() {
                self.look = Some((id, [x, y]))
            }
        }
    }
    pub fn step(&mut self) -> [f32; 4] {
        [
            self.forward,
            self.right,
            std::mem::take(&mut self.turn),
            std::mem::take(&mut self.tilt),
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn layout() -> Layout {
        Layout::parse(include_bytes!("../assets/ui/layout.json")).unwrap()
    }
    #[test]
    fn zero_width_cannot_produce_a_touch_transform() {
        let mut value: serde_json::Value =
            serde_json::from_slice(include_bytes!("../assets/ui/layout.json")).unwrap();
        value["design"][0] = 0.into();
        assert!(Layout::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    }
    #[test]
    fn wide_surface_preserves_vertical_coverage() {
        let l = layout();
        let [w, h, s] = l.view(l.design.map(|n| n as u32));
        assert_eq!([w * s, h * s], l.design);
        let [w2, h2, s2] = l.view([(2. * w) as u32, h as u32]);
        assert_eq!(h, h2);
        assert!(w2 > w);
        assert_eq!(s, s2);
    }
    #[test]
    fn independent_stick_and_swipe_consume_drag_once() {
        let l = layout();
        let mut m = Motion::default();
        let [x, y] = l.stick;
        let [u, v] = l.action;
        m.contact(&l, 1, Some(l.stick));
        m.contact(&l, 1, Some([x, y - l.stick_radius]));
        m.contact(&l, 2, Some([u, v]));
        m.contact(&l, 2, Some([u + l.stick_radius, v]));
        let [f, _, turn, _] = m.step();
        assert_eq!(f, 1.);
        assert!(turn > 0.);
        assert_eq!(m.step(), [1., 0., 0., 0.]);
        m.contact(&l, 1, None);
        assert_eq!(m.step(), [0.; 4]);
    }
}
