// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::session::{Action, Page, Session};
use ab_glyph::{Font, FontArc, ScaleFont};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Mark {
    pub xy: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub box_data: [f32; 4],
}
#[derive(Default)]
pub struct Overlay {
    pub vertices: Vec<Mark>,
    pub hits: Vec<([f32; 4], Action)>,
}
struct Glyph {
    uv: [f32; 4],
    bounds: [f32; 4],
    advance: f32,
}
pub struct Atlas {
    pub pixels: Vec<u8>,
    pub side: u32,
    chars: HashMap<(bool, char), Glyph>,
}

const GOLD: [f32; 4] = [1., 0.825, 0.5, 1.];
const CREAM: [f32; 4] = [1., 0.981, 0.882, 1.];
const INK: [f32; 4] = [0.04, 0.16, 0.13, 0.94];
const PETROL: [f32; 4] = [0.016, 0.16, 0.19, 0.92];
type Rect = [f32; 4];
fn contains([x, y, w, h]: Rect, [u, v]: [f32; 2]) -> bool {
    (x..x + w).contains(&u) && (y..y + h).contains(&v)
}
impl Overlay {
    pub fn hit(&self, p: [f32; 2]) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|h| contains(h.0, p))
            .map(|h| h.1)
    }
}
impl Atlas {
    pub fn bake(title: Vec<u8>, sans: Vec<u8>) -> Result<Self, String> {
        const SIDE: usize = 2048;
        let mut atlas = Self {
            pixels: vec![0; SIDE * SIDE],
            side: SIDE as u32,
            chars: HashMap::new(),
        };
        let (mut x, mut y, mut line) = (1usize, 1usize, 0usize);
        for (display, source, em) in [(true, title, 116.), (false, sans, 56.)] {
            let font = FontArc::try_from_vec(source).map_err(|e| format!("ui: {e}"))?;
            let scaled = font.as_scaled(em);
            for c in (' '..='~').chain("äÄüÜöÖß·–…„“×".chars()) {
                let glyph = scaled.scaled_glyph(c);
                let advance = scaled.h_advance(glyph.id) / em;
                let mut entry = Glyph {
                    uv: [0.; 4],
                    bounds: [0.; 4],
                    advance,
                };
                if let Some(outline) = font.outline_glyph(glyph) {
                    let b = outline.px_bounds();
                    let (w, h) = (b.width() as usize, b.height() as usize);
                    if x + w + 2 >= SIDE {
                        x = 1;
                        y += line + 2;
                        line = 0
                    }
                    if y + h + 1 >= SIDE || w + 2 >= SIDE {
                        return Err("Schriftatlas voll".into());
                    }
                    outline.draw(|u, v, a| {
                        atlas.pixels[(v as usize + y) * SIDE + x + u as usize] = (a * 255.) as u8
                    });
                    entry.uv = [x, y, w, h].map(|v| v as f32 / SIDE as f32);
                    entry.bounds = [b.min.x, b.min.y, b.width(), b.height()].map(|v| v / em);
                    line = line.max(h);
                    x += w + 2;
                }
                atlas.chars.insert((display, c), entry);
            }
        }
        Ok(atlas)
    }
    pub fn paint(
        &self,
        s: &Session,
        dims: [f32; 2],
        mouse: Option<[f32; 2]>,
        touch: bool,
    ) -> Overlay {
        let mut p = Painter {
            fonts: self,
            out: Overlay::default(),
            mouse,
            dims,
        };
        p.draw(s, touch);
        p.out
    }
}
struct Painter<'a> {
    fonts: &'a Atlas,
    out: Overlay,
    mouse: Option<[f32; 2]>,
    dims: [f32; 2],
}
impl Painter<'_> {
    fn quad(&mut self, rect: Rect, uv: Rect, color: [f32; 4], radius: f32) {
        self.oriented_quad(rect, uv, color, radius, glam::Vec2::X)
    }
    fn oriented_quad(
        &mut self,
        rect: Rect,
        uv: Rect,
        color: [f32; 4],
        radius: f32,
        axis: glam::Vec2,
    ) {
        let [x, y, w, h] = rect;
        for (i, j) in [(0., 0.), (1., 0.), (1., 1.), (1., 1.), (0., 1.), (0., 0.)] {
            let p = glam::Vec2::new(x, y) + axis * (i * w) + axis.perp() * (j * h);
            self.out.vertices.push(Mark {
                xy: [2. * p.x / self.dims[0] - 1., 1. - 2. * p.y / self.dims[1]],
                uv: [uv[0] + uv[2] * i, uv[1] + uv[3] * j],
                color,
                box_data: [w, h, radius, 0.],
            })
        }
    }
    fn panel(&mut self, rect: Rect, color: [f32; 4], radius: f32) {
        self.quad(rect, [0., 0., 1., 1.], color, radius)
    }
    fn label(
        &mut self,
        text: &str,
        at: [f32; 2],
        size: f32,
        display: bool,
        color: [f32; 4],
        align: f32,
    ) {
        let glyph = |c| {
            &self.fonts.chars[&(
                display,
                if self.fonts.chars.contains_key(&(display, c)) {
                    c
                } else {
                    '?'
                },
            )]
        };
        let length = text.chars().map(|c| glyph(c).advance).sum::<f32>() * size;
        let mut x = at[0] - align * length;
        let y = at[1] + size * 0.305;
        for c in text.chars() {
            let g = glyph(c);
            let [u, v, w, h] = g.bounds;
            let delta = g.advance;
            if w > 0. {
                self.quad(
                    [x + u * size, y + v * size, w * size, h * size],
                    g.uv,
                    color,
                    -1.,
                )
            }
            x += delta * size;
        }
    }
    fn button(&mut self, r: Rect, name: &str, a: Action, primary: bool, fs: f32) {
        self.out.hits.push((r, a));
        let [x, y, w, h] = r;
        let hovered = self.mouse.is_some_and(|p| contains(r, p));
        let bg = match (primary, hovered) {
            (true, true) => CREAM,
            (true, false) => GOLD,
            (false, true) => [0.17, 0.37, 0.27, 0.96],
            _ => INK,
        };
        let rad = h * 0.28;
        self.panel(
            r,
            if primary {
                GOLD
            } else {
                [0.88, 0.87, 0.64, 0.58]
            },
            rad,
        );
        self.panel([x + 1., y + 1., w - 2., h - 2.], bg, rad);
        self.label(
            name,
            [x + w * 0.5, y + h * 0.5],
            fs,
            false,
            if primary { INK } else { CREAM },
            0.5,
        );
    }
    fn circle(&mut self, [x, y]: [f32; 2], r: f32, col: [f32; 4]) {
        self.panel([x - r, y - r, r * 2., r * 2.], col, r)
    }
    fn hud_panel(&mut self, [x, y, w, h]: Rect, hovered: bool) {
        let edge = [1., 0.83, 0.51, if hovered { 0.85 } else { 0.29 }];
        let fill = if hovered {
            [0.04, 0.3, 0.31, 0.96]
        } else {
            PETROL
        };
        self.panel([x, y, w, h], edge, h * 0.5);
        self.panel([x + 1., y + 1., w - 2., h - 2.], fill, h * 0.5 - 1.);
    }
    fn objective_icon(&mut self, [x, y]: [f32; 2], has_key: bool) {
        if has_key {
            // Arched double gate with a central lock.
            self.circle([x, y - 1.], 10.5, GOLD);
            self.circle([x, y - 1.], 8.3, PETROL);
            self.panel([x - 9., y - 1., 18., 11.], PETROL, 0.);
            for dx in [-9.5_f32, -4.75, 0., 4.75, 9.5] {
                let top = if dx.abs() > 5. { -1. } else { -9. };
                self.panel([x + dx - 1., y + top, 2., 12. - top], GOLD, 1.);
            }
            self.panel([x - 10., y + 8., 20., 2.], GOLD, 1.);
            self.panel([x - 10., y - 2., 20., 2.], GOLD, 1.);
            self.circle([x, y + 3.5], 2.2, CREAM);
        } else {
            // Work in the key's own axes to keep the teeth square to the shaft.
            let axis = glam::Vec2::new(-1., 1.).normalize();
            let bow = glam::Vec2::new(x + 5.5, y - 5.5);
            let mut stroke = |along: f32, across: f32, w: f32, h: f32| {
                let p = bow + axis * along + axis.perp() * across;
                self.oriented_quad([p.x, p.y, w, h], [0., 0., 1., 1.], GOLD, 0.9, axis);
            };
            stroke(5., -1.25, 17.5, 2.5);
            stroke(19., -6., 2.5, 6.);
            stroke(14.5, -4.5, 2.5, 4.5);
            stroke(8., -2.6, 2., 5.2);
            self.circle(bow.into(), 6.75, GOLD);
            self.circle(bow.into(), 4.3, PETROL);
            self.panel([x - 10., y - 7., 6., 1.5], CREAM, 0.75);
            self.panel([x - 7.75, y - 10., 1.5, 7.5], CREAM, 0.75);
        }
    }
    fn pause_button(&mut self, rect: Rect) {
        let [x, y, w, h] = rect;
        let hovered = self.mouse.is_some_and(|p| contains(rect, p));
        self.out.hits.push((rect, Action::Back));
        self.hud_panel(rect, hovered);
        for offset in [0.38, 0.54] {
            self.panel(
                [x + w * offset, y + h * 0.34, w * 0.08, h * 0.32],
                CREAM,
                w * 0.04,
            );
        }
    }
    fn reticle(&mut self, [x, y]: [f32; 2], r: f32) {
        for (tint, half) in [(INK, 1.55), (CREAM, 0.75)] {
            for sign in [-1., 1.] {
                let p = sign * r;
                let length = r * 0.43 + half * 2.;
                self.panel(
                    [x + p - length * 0.5, y - half, length, half * 2.],
                    tint,
                    half,
                );
                self.panel(
                    [x - half, y + p - length * 0.5, half * 2., length],
                    tint,
                    half,
                );
            }
            self.circle([x, y], half + 0.65, tint);
        }
    }
    fn draw(&mut self, s: &Session, touch: bool) {
        use Action::*;
        use Page::*;
        let l = &s.layout;
        let [w, h] = self.dims;
        let x = l.margin;
        let top = (h - l.design[1]) * 0.5;
        let n = l.normal;
        let gap = l.gap;
        let b = |i: f32| [x, top + l.menu_y + i * (l.row + gap), l.menu_width, l.row];
        let card = |i: usize| {
            [
                x,
                top + l.picker_y + i as f32 * l.picker_row,
                l.card_width,
                l.card_height,
            ]
        };
        let back = [x, top + l.back_y, l.menu_width * 0.56, l.row];
        if s.page == Play {
            let Some(g) = s.game.as_ref() else { return };
            let m = l.hud_margin;
            let row = l.badge;
            let width = l.menu_width * 0.8;
            let mid = m + l.pause_size * 0.5;
            let y = mid - row * 0.5;
            self.hud_panel([m, y, width, row], false);
            self.objective_icon([m + row * 0.6, mid], g.key);
            self.panel(
                [m + row * 1.1, mid - 10., 1., 20.],
                [1., 0.83, 0.51, 0.46],
                0.5,
            );
            self.label(
                if g.key {
                    "Schließe das Tor auf"
                } else {
                    "Finde den Schlüssel"
                },
                [m + row * 1.4, mid],
                n,
                false,
                CREAM,
                0.,
            );
            if g.saw || g.fuel > 0 {
                let left = m + width + gap;
                let span = l.menu_width * 0.48;
                self.hud_panel([left, y, span, row], false);
                self.label(
                    &format!("{}  ·  {}", if g.saw { "Säge" } else { "Benzin" }, g.fuel),
                    [left + span * 0.5, mid],
                    n,
                    false,
                    GOLD,
                    0.5,
                )
            }
            let pause = l.pause_size;
            self.pause_button([w - m - pause, m, pause, pause]);
            let center = [0.5 * w, 0.5 * h];
            self.reticle(center, l.reticle);
            if let Some([hx, hz]) = g.hint() {
                let angle = (hx - g.x).atan2(g.z - hz) - g.yaw;
                self.circle(
                    [
                        center[0] + angle.sin() * l.hint_radius,
                        center[1] - angle.cos() * l.hint_radius,
                    ],
                    l.reticle * 1.6,
                    GOLD,
                );
            }
            let pos = [w - l.design[0] + l.action[0], h - l.design[1] + l.action[1]];
            if touch {
                let stick = [l.stick[0], l.stick[1] + h - l.design[1]];
                let r = l.stick_radius;
                self.circle(stick, r, [1., 1., 1., 0.24]);
                self.circle(stick, r * 0.97, [0.05, 0.13, 0.08, 0.32]);
                self.circle(
                    [
                        stick[0] + s.controls.right * r * 0.68,
                        stick[1] - s.controls.forward * r * 0.68,
                    ],
                    r * 0.36,
                    [1., 0.98, 0.87, 0.75],
                );
            }
            if let Some((_, label)) = g.target() {
                let text = if touch {
                    label
                } else {
                    format!("E   ·   {label}")
                };
                let width = l.menu_width;
                let rect = [(w - width) * 0.5, l.prompt_y + h - l.design[1], width, row];
                self.button(rect, &text, Use, true, n);
                if touch {
                    let r = l.button_radius;
                    self.circle(pos, r, GOLD);
                    self.label("Aktion", pos, n, false, INK, 0.5);
                    self.out
                        .hits
                        .push(([pos[0] - r, pos[1] - r, 2. * r, 2. * r], Use))
                }
            }
        } else {
            let head = match s.page {
                Home => "",
                Size => "Neuer Garten",
                Saves(_) => "Meine Gärten",
                Confirm(_) => "Garten löschen?",
                Help => "Spielhilfe",
                Pause => "Pause",
                Win => "Tor geöffnet!",
                Play => unreachable!(),
            };
            let dim = s.game.is_some();
            if dim {
                self.panel([0., 0., w, h], [0.02, 0.09, 0.058, 0.67], 0.);
            }
            let fs = l.small;
            if s.page != Home {
                self.label(head, [x, l.heading_y + top], l.heading, true, CREAM, 0.);
            }
            match s.page {
                Home => {
                    let title = top + l.title_y;
                    self.panel([x, title - l.title, l.menu_width * 0.25, 2.], GOLD, 1.);
                    self.label("Garten", [x, title], l.title, true, CREAM, 0.);
                    self.label(
                        "labyrinth",
                        [x, title + l.title * 0.85],
                        l.title,
                        true,
                        GOLD,
                        0.,
                    );
                    self.label(
                        "Finde den Schlüssel zum Gartentor.",
                        [x, title + l.title * 1.64],
                        n,
                        false,
                        CREAM,
                        0.,
                    );
                    self.button(b(0.), "Neuer Garten", Go(Size), true, n);
                    self.button(b(1.), "Meine Gärten", Go(Saves(0)), false, n);
                    self.button(b(2.), "Spielhilfe", Go(Help), false, n);
                }
                Size => {
                    for (i, [name, duration]) in l.sizes.iter().enumerate() {
                        let r = card(i);
                        self.button(r, "", New(i), false, n);
                        self.label(name, [x + n, r[1] + r[3] * 0.5], n, false, CREAM, 0.);
                        self.label(
                            duration,
                            [x + r[2] - n, r[1] + r[3] * 0.5],
                            n,
                            false,
                            GOLD,
                            1.,
                        );
                    }
                    self.label(
                        "Geschätzte Spielzeit · kein Zeitlimit",
                        [x, back[1] - l.line * 0.62],
                        fs,
                        false,
                        CREAM,
                        0.,
                    );
                    self.button(back, "Zurück", Back, false, n)
                }
                Saves(page) => {
                    let page_size = l.page_size;
                    for (i, slot) in s
                        .slots
                        .iter()
                        .skip(page * page_size)
                        .take(page_size)
                        .enumerate()
                    {
                        let [u, v, span, ht] = card(i);
                        let width = span - ht - gap;
                        self.button([u, v, width, ht], "", Load(slot.seed), false, n);
                        self.label(&slot.name, [u + n, v + ht * 0.31], n, false, CREAM, 0.);
                        self.label(
                            &slot.last_visit,
                            [u + width - n, v + ht * 0.31],
                            fs,
                            false,
                            CREAM,
                            1.,
                        );
                        self.label(
                            &format!(
                                "{}  ·  {} Min.  ·  {}",
                                l.sizes[slot.size][0],
                                slot.elapsed as u32 / 60,
                                if slot.won {
                                    "Geschafft"
                                } else if slot.key {
                                    "Schlüssel gefunden"
                                } else {
                                    "Auf der Suche"
                                }
                            ),
                            [u + n, v + ht * 0.72],
                            fs,
                            false,
                            GOLD,
                            0.,
                        );
                        self.button(
                            [u + width + gap, v, ht, ht],
                            "×",
                            Go(Confirm(slot.seed)),
                            false,
                            n * 1.4,
                        );
                    }
                    if s.slots.is_empty() {
                        self.label(
                            "Deine Gärten werden automatisch gespeichert.",
                            [x, top + l.help_y],
                            n,
                            false,
                            CREAM,
                            0.,
                        );
                        self.button(b(0.), "Ersten Garten anlegen", Go(Size), true, n)
                    }
                    self.button(back, "Zurück", Back, false, n);
                    if page > 0 {
                        self.button(
                            [x + l.card_width - 2. * l.row - gap, back[1], l.row, l.row],
                            "<",
                            Go(Saves(page - 1)),
                            false,
                            n,
                        )
                    }
                    if s.slots.len() > (page + 1) * page_size {
                        self.button(
                            [x + l.card_width - l.row, back[1], l.row, l.row],
                            ">",
                            Go(Saves(page + 1)),
                            false,
                            n,
                        )
                    }
                }
                Confirm(id) => {
                    if let Some(slot) = s.slots.iter().find(|slot| slot.seed == id) {
                        self.label(&slot.name, [x, top + l.help_y], n * 1.4, false, GOLD, 0.)
                    }
                    self.label(
                        "Alle Fortschritte in diesem Garten gehen verloren.",
                        [x, top + l.help_y + l.line],
                        n,
                        false,
                        CREAM,
                        0.,
                    );
                    self.button(b(0.), "Behalten", Back, true, n);
                    self.button(b(1.), "Endgültig löschen", Delete(id), false, n)
                }
                Help => {
                    let lines = if touch {
                        [
                            "Links bewegen, rechts umsehen",
                            "Tippe auf Aktion, wenn du nahe genug bist.",
                        ]
                    } else {
                        [
                            "W A S D   ·   Gehen       Maus   ·   Umsehen",
                            "E / Klick   ·   Interagieren       Esc   ·   Pause",
                        ]
                    };
                    for (i, text) in [
                        lines[0],
                        lines[1],
                        "Folge den Tieren oder untersuche das Tor.",
                        "Die Glocke weist dir die Richtung zum Ausgang.",
                        "Pilze verändern Wege. Das Versteck bleibt.",
                        "Die Säge durchtrennt junge Triebe.",
                        "Ein Kanister reicht für einen zweiten Schnitt.",
                    ]
                    .iter()
                    .enumerate()
                    {
                        self.label(
                            text,
                            [x, top + l.help_y + i as f32 * l.line],
                            n,
                            false,
                            if i < 2 { GOLD } else { CREAM },
                            0.,
                        );
                    }
                    self.button(back, "Zurück", Back, false, n);
                }
                Pause | Win => {
                    let win = s.page == Win;
                    if let Some(g) = &s.game {
                        self.label(
                            &format!(
                                "{}  ·  {} Min.  ·  {} Verwandlungen",
                                l.sizes[g.size][0],
                                g.elapsed as u32 / 60,
                                g.changes
                            ),
                            [x, top + l.help_y],
                            n,
                            false,
                            GOLD,
                            0.,
                        )
                    }
                    self.label(
                        if win {
                            "Du hast den Weg aus dem Garten gefunden."
                        } else {
                            "Dein Garten wird automatisch gespeichert."
                        },
                        [x, top + l.help_y + l.line],
                        n,
                        false,
                        CREAM,
                        0.,
                    );
                    if let Some(clue) = s.game.as_ref().and_then(garden::Game::known_clue) {
                        self.label(
                            &clue,
                            [x, top + l.help_y + l.line * 2.],
                            n,
                            false,
                            CREAM,
                            0.,
                        );
                    }
                    self.button(
                        b(0.),
                        if win { "Neuer Garten" } else { "Weiterspielen" },
                        if win { Go(Size) } else { Back },
                        true,
                        n,
                    );
                    self.button(b(1.), "Hauptmenü", Go(Home), false, n);
                }
                _ => {}
            }
            let mut right = w - l.hud_margin;
            for (action, name) in [
                (Sound, if s.sound { "Ton an" } else { "Ton aus" }),
                (Fullscreen, "Vollbild"),
                (Quit, "Beenden"),
            ] {
                if (touch && action != Sound) || (action == Quit && s.page != Home) {
                    continue;
                }
                let width = l.badge * 2.38;
                right -= width;
                self.button(
                    [right, l.hud_margin, width, l.badge],
                    name,
                    action,
                    false,
                    l.small,
                );
                right -= gap;
            }
            self.label(
                &format!("v{}   ·   AGPL-3.0-or-later", env!("CARGO_PKG_VERSION")),
                [x, h - l.footer],
                fs * 0.87,
                false,
                CREAM,
                0.,
            );
        }
        if s.message_time > 0. && !s.message.is_empty() {
            let width =
                (s.message.chars().count() as f32 * l.normal * 0.53 + l.margin).min(w - l.margin);
            let y = if s.page == Play {
                l.message_y
            } else {
                h - l.margin
            };
            self.panel(
                [(w - width) * 0.5, y - l.badge * 0.5, width, l.badge],
                INK,
                l.gap,
            );
            self.label(
                &s.message,
                [w * 0.5, y],
                l.normal
                    .min((width - gap) * 1.76 / s.message.chars().count() as f32),
                false,
                CREAM,
                0.5,
            )
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn loaded() -> (Atlas, Session) {
        let a = Atlas::bake(
            include_bytes!("../assets/ui/DMSerifDisplay-Regular.ttf").to_vec(),
            include_bytes!("../assets/ui/Lato-Bold.ttf").to_vec(),
        )
        .unwrap();
        let s = Session::new(
            crate::controls::Layout::parse(include_bytes!("../assets/ui/layout.json")).unwrap(),
            garden::Config::parse(include_bytes!("../assets/world.json")).unwrap(),
            garden::Store::new(std::env::temp_dir().join("gartenlabyrinth-ui-readonly")),
        );
        (a, s)
    }
    #[test]
    fn text_rasterizes_german_search_prompts() {
        let (a, _) = loaded();
        assert!(a.pixels.iter().any(|&v| v > 160));
        for c in "Säge öffnen Fußweg Schlüssel".chars() {
            assert!(a.chars.contains_key(&(false, c)))
        }
    }
    #[test]
    fn save_menu_displays_the_latest_visit() {
        let (a, mut s) = loaded();
        s.page = Page::Saves(0);
        s.slots.push(garden::Slot {
            seed: 1,
            size: 0,
            elapsed: 0.,
            key: false,
            won: false,
            name: "Rosenmühle".into(),
            last_visit: "gerade eben".into(),
        });
        let before = a.paint(&s, s.layout.design, None, true).vertices;
        s.slots[0].last_visit = "vor 18 Tagen".into();
        let after = a.paint(&s, s.layout.design, None, true).vertices;
        assert!(before.len() != after.len() || before.iter().zip(after).any(|(x, y)| x.uv != y.uv));
    }
    #[test]
    fn new_objective_changes_the_icon_and_keeps_the_full_pause_hit_area() {
        let (atlas, mut s) = loaded();
        s.page = Page::Play;
        s.game = Some(garden::Game::new(&s.config, 0, 7).unwrap());
        let icons = [false, true].map(|has_key| {
            s.game.as_mut().unwrap().key = has_key;
            let l = &s.layout;
            let [w, h] = l.design;
            let m = l.hud_margin;
            let side = l.pause_size;
            let overlay = atlas.paint(&s, l.design, None, true);
            for inset in [1., side * 0.5, side - 1.] {
                assert_eq!(overlay.hit([w - m - inset, m + inset]), Some(Action::Back));
            }
            assert_eq!(overlay.hit([w * 0.5, h * 0.5]), None);
            overlay
                .vertices
                .iter()
                .filter(|v| {
                    let [x, y] = v.xy;
                    (x + 1.) * w * 0.5 < m + l.badge && (1. - y) * h * 0.5 < m + side
                })
                .map(|v| v.xy)
                .collect::<Vec<_>>()
        });
        assert_ne!(icons[0], icons[1]);
    }
    #[test]
    fn every_size_and_menu_is_reachable_by_touch() {
        let (a, mut s) = loaded();
        let dims = s.layout.design;
        for page in [
            Page::Home,
            Page::Size,
            Page::Pause,
            Page::Help,
            Page::Confirm(2),
            Page::Saves(0),
            Page::Win,
        ] {
            s.page = page;
            let overlay = a.paint(&s, dims, None, true);
            assert!(!overlay.hits.is_empty(), "{page:?}");
            for &([x, y, w, h], action) in &overlay.hits {
                assert!(
                    x >= 0. && y >= 0. && x + w <= dims[0] && y + h <= dims[1],
                    "{action:?}"
                );
                assert_eq!(overlay.hit([x + w * 0.5, y + h * 0.5]), Some(action));
            }
            if page == Page::Size {
                assert_eq!(
                    overlay
                        .hits
                        .iter()
                        .filter(|h| matches!(h.1, Action::New(_)))
                        .count(),
                    4
                )
            }
        }
    }
}
