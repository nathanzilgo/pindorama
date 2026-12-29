//! Afinador em forma de berimbau: a vara é a escala e a baqueta é o ponteiro. A versão pequena
//! ocupa o letreiro do trio elétrico e acompanha quem toca, sem cortar o som.

use super::canvas::{Canvas, WIDTH, hex};
use super::{CREAM, INK, PEDAL_H, PEDAL_Y, YELLOW};
use crate::dsp::Ear;
use egui::{Align2, Color32};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const STORY: &str = "BERIMBAU · Na roda de capoeira, uma pedra ou moeda encostada no arame muda \
    a nota, e a cabaça faz ecoar. Aqui ele ouve a sua corda e mostra para onde girar.";

const NAMES: [(&str, &str); 12] = [
    ("C", "DÓ"),
    ("C#", "DÓ SUSTENIDO"),
    ("D", "RÉ"),
    ("D#", "RÉ SUSTENIDO"),
    ("E", "MI"),
    ("F", "FÁ"),
    ("F#", "FÁ SUSTENIDO"),
    ("G", "SOL"),
    ("G#", "SOL SUSTENIDO"),
    ("A", "LÁ"),
    ("A#", "LÁ SUSTENIDO"),
    ("B", "SI"),
];

/// Diferença que o ouvido já não percebe, em centésimos de semitom.
const IN_TUNE: f32 = 3.0;

const GREEN: Color32 = hex(0x3FD07A);
const ORANGE: Color32 = hex(0xFF8A3C);

#[derive(Default)]
pub struct Tuner {
    /// Até onde o áudio já foi lido.
    read: usize,
    /// Últimas medidas; a do meio descarta um erro isolado.
    recent: VecDeque<f64>,
    heard: Option<Instant>,
    hz: f64,
    /// Número MIDI da nota mais próxima.
    note: i32,
    cents: f32,
}

impl Tuner {
    pub fn listen(&mut self, ear: &Ear) {
        let end = ear.heard();
        let pitch = if end == self.read { None } else { ear.pitch() };
        self.read = end;
        let silent = self
            .heard
            .is_none_or(|t| t.elapsed() > Duration::from_millis(300));
        if silent {
            self.recent.clear();
        }
        let Some(hz) = pitch else {
            return;
        };
        self.recent.push_back(hz);
        if self.recent.len() > 5 {
            self.recent.pop_front();
        }
        let mut sorted: Vec<f64> = self.recent.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        self.hz = sorted[sorted.len() / 2];

        let midi = 69.0 + 12.0 * (self.hz / 440.0).log2();
        let note = midi.round() as i32;
        let cents = 100.0 * (midi - midi.round()) as f32;
        // Na mesma nota o ponteiro desliza; em outra, salta.
        self.cents = if note == self.note && !silent {
            self.cents + 0.3 * (cents - self.cents)
        } else {
            cents
        };
        self.note = note;
        self.heard = Some(Instant::now());
    }

    /// Se há nota para mostrar e se ela está afinada.
    fn state(&self) -> (bool, bool) {
        let live = self
            .heard
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        (live, live && self.cents.abs() < IN_TUNE)
    }

    fn advice(&self) -> &'static str {
        match self.cents {
            cents if cents.abs() < IN_TUNE => "AFINADO",
            ..0.0 => "APERTE",
            _ => "AFROUXE",
        }
    }

    fn cents_text(&self) -> String {
        match self.cents.round() as i32 {
            0 => "0 cents".into(),
            cents => format!("{cents:+} cents"),
        }
    }

    /// Versão pequena, dentro da área do letreiro.
    pub fn draw_small(&self, c: &Canvas, area: [f32; 4]) {
        let (live, tuned) = self.state();
        let accent = if tuned { GREEN } else { ORANGE };
        let (center, muted) = (Align2::CENTER_CENTER, CREAM.gamma_multiply(0.65));
        let [x, y, ..] = area;
        c.rect(area, 8.0, hex(0x1D120C));
        c.frame(area, 8.0, 2.0, if tuned { GREEN } else { hex(0x8A5A2B) });

        // Escala reta de -50 a +50 cents.
        let (cx, cy) = (x + 325.0, y + 44.0);
        let at = |cents: f32| cx + cents * 2.8;
        c.line(&[[at(-50.0), cy], [at(50.0), cy]], 4.0, hex(0xB87534));
        c.line(&[[at(-IN_TUNE), cy], [at(IN_TUNE), cy]], 8.0, GREEN);
        for i in -10..=10 {
            let long = i % 5 == 0;
            let (tick, h) = (at(i as f32 * 5.0), if long { 12.0 } else { 7.0 });
            c.line(&[[tick, cy + 7.0], [tick, cy + 7.0 + h]], 1.3, CREAM);
        }
        for (cents, text) in [(-50.0, "-50"), (0.0, "0"), (50.0, "+50")] {
            c.label(at(cents), cy + 30.0, 10.5, center, text, CREAM);
        }

        let (left, right) = (x + 82.0, x + 544.0);
        if !live {
            c.title(left, y + 38.0, 50.0, center, "–", muted);
            c.label(left, y + 76.0, 11.0, center, "toque uma corda", muted);
            return;
        }
        let needle = at(self.cents);
        c.line(&[[needle, cy - 28.0], [needle, cy + 6.0]], 4.0, accent);
        c.circle(needle, cy - 28.0, 5.0, accent);
        let (letter, name) = NAMES[self.note.rem_euclid(12) as usize];
        let ink = if tuned { GREEN } else { CREAM };
        c.title(left, y + 36.0, 58.0, center, letter, ink);
        c.label(left, y + 78.0, 11.0, center, name, CREAM);
        c.title(right, y + 25.0, 28.0, center, self.advice(), accent);
        c.label(right, y + 51.0, 13.0, center, &self.cents_text(), CREAM);
    }

    pub fn draw(&self, c: &Canvas) {
        let (live, tuned) = self.state();
        let green = GREEN;
        let accent = if tuned { green } else { ORANGE };
        let (center, muted) = (Align2::CENTER_CENTER, CREAM.gamma_multiply(0.65));

        let panel = [16.0, PEDAL_Y, 1088.0, PEDAL_H];
        c.rect(panel, 14.0, hex(0x2A1810));
        c.frame(panel, 14.0, 3.0, if tuned { green } else { hex(0x8A5A2B) });

        // A vara é um arco de 120° em volta da cabaça.
        let (cx, cy, r) = (WIDTH / 2.0, PEDAL_Y + 268.0, 212.0);
        let on_arc = |cents: f32, r: f32| {
            let (sin, cos) = (cents / 50.0 * 60f32).to_radians().sin_cos();
            [cx + sin * r, cy - cos * r]
        };
        let rod = |from: f32, to: f32| -> Vec<[f32; 2]> {
            (0..=40)
                .map(|i| on_arc(from + (to - from) * i as f32 / 40.0, r))
                .collect()
        };
        let wire = [on_arc(-52.0, r), on_arc(52.0, r)];
        c.line(&wire, 1.6, hex(0xD8D2C4));
        c.line(&rod(-56.0, 56.0), 9.0, hex(0x5E3515));
        c.line(&rod(-56.0, 56.0), 5.0, hex(0xB87534));
        c.line(&rod(-IN_TUNE, IN_TUNE), 9.0, green);
        for i in -10..=10 {
            let cents = i as f32 * 5.0;
            let long = i % 5 == 0;
            let from = if long { 19.0 } else { 14.0 };
            c.line(
                &[on_arc(cents, r + 8.0), on_arc(cents, r + from)],
                1.5,
                CREAM,
            );
            if long {
                let [x, y] = on_arc(cents, r + 31.0);
                let text = if i == 0 {
                    "0".into()
                } else {
                    format!("{cents:+.0}")
                };
                c.label(x, y, 12.0, center, &text, CREAM);
            }
        }

        // Baqueta e cabaça.
        let stick = if live { self.cents } else { 0.0 };
        let color = if live { accent } else { muted };
        c.line(&[on_arc(stick, 30.0), on_arc(stick, r - 12.0)], 4.0, color);
        c.circle(
            on_arc(stick, r - 12.0)[0],
            on_arc(stick, r - 12.0)[1],
            5.0,
            color,
        );
        c.circle(cx + 2.0, cy + 4.0, 43.0, Color32::from_black_alpha(110));
        c.circle(cx, cy, 42.0, hex(0xC98A3A));
        c.circle(cx, cy, 34.0, hex(0xE0A855));
        c.ring(cx, cy, 38.0, 1.5, hex(0x8A5A2B));
        c.circle(cx, cy, 24.0, INK);
        c.led([cx, cy], tuned, green);

        // Nota de um lado, medida e conselho do outro.
        let (left, right) = (190.0, 930.0);
        if !live {
            c.title(left, PEDAL_Y + 150.0, 110.0, center, "–", muted);
            c.label(
                left,
                PEDAL_Y + 236.0,
                15.0,
                center,
                "toque uma corda",
                muted,
            );
        } else {
            let (letter, name) = NAMES[self.note.rem_euclid(12) as usize];
            let ink = if tuned { green } else { CREAM };
            c.title(left, PEDAL_Y + 150.0, 130.0, center, letter, ink);
            let octave = self.note.div_euclid(12) - 1;
            let text = format!("{name} · oitava {octave}");
            c.label(left, PEDAL_Y + 236.0, 15.0, center, &text, CREAM);

            c.title(right, PEDAL_Y + 130.0, 46.0, center, self.advice(), accent);
            let text = self.cents_text();
            c.label(right, PEDAL_Y + 176.0, 20.0, center, &text, CREAM);
            let text = format!("{:.1} Hz", self.hz).replace('.', ",");
            c.label(right, PEDAL_Y + 204.0, 15.0, center, &text, muted);
        }
        c.label(right, PEDAL_Y + 270.0, 12.0, center, "LÁ = 440 Hz", muted);
        let text = "saída muda enquanto você afina";
        c.label(right, PEDAL_Y + 290.0, 12.0, center, text, YELLOW);
    }
}
