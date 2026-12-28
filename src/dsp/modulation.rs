//! CALÇADÃO (chorus) e REPENTE (delay).

use super::util::{DelayLine, Glide, OnePole};
use nice_plug::prelude::Enum;
use std::f64::consts::TAU;

/// Chorus estéreo de três vozes defasadas em 120°, com os canais em ondas opostas.
pub struct Calcadao {
    fs: f64,
    line: DelayLine,
    phase: f64,
    low_cut: OnePole,
    high_cut: [OnePole; 2],
}

impl Calcadao {
    pub fn new(fs: f64) -> Self {
        Self {
            fs,
            line: DelayLine::new(0.030 * fs),
            phase: 0.0,
            low_cut: OnePole::new(160.0, fs),
            high_cut: [OnePole::new(7500.0, fs); 2],
        }
    }

    /// Devolve o sinal já misturado. `mix` em 1 é metade seco, metade ondas. As ondas nascem
    /// da soma dos lados; o sinal seco continua estéreo.
    pub fn process(&mut self, x: [f64; 2], rate_hz: f64, depth: f64, mix: f64) -> [f64; 2] {
        self.phase = (self.phase + rate_hz / self.fs).fract();
        // Menos excursão em velocidades altas, para a desafinação não crescer junto.
        let sweep = depth * 0.0032 / (1.0 + 0.8 * rate_hz);
        let mut wet = [0.0; 2];
        for voice in 0..3 {
            let lfo = (TAU * (self.phase + voice as f64 / 3.0)).sin();
            let base = 0.0075 + 0.0021 * voice as f64;
            let pan = [1.0, 0.6, 0.2][voice];
            wet[0] += pan * self.line.read((base + sweep * lfo) * self.fs);
            wet[1] += (1.2 - pan) * self.line.read((base - sweep * lfo) * self.fs);
        }
        self.line.push(self.low_cut.hp(0.5 * (x[0] + x[1])));
        std::array::from_fn(|c| (1.0 - 0.3 * mix) * x[c] + 0.55 * mix * self.high_cut[c].lp(wet[c]))
    }
}

#[derive(Clone, Copy, PartialEq, Enum)]
pub enum DelayKind {
    #[id = "digital"]
    #[name = "DIGITAL"]
    Digital,
    #[id = "analog"]
    #[name = "ANALÓGICO"]
    Analog,
    #[id = "tape"]
    #[name = "FITA"]
    Tape,
}

/// Delay estéreo. No modo desafio as repetições alternam entre os lados, como dois
/// repentistas respondendo um ao outro.
pub struct Repente {
    fs: f64,
    lines: [DelayLine; 2],
    time: Glide,
    low_cut: [OnePole; 2],
    high_cut: [OnePole; 2],
    kind: DelayKind,
    phase: [f64; 2],
}

impl Repente {
    pub const MAX_SECONDS: f64 = 2.0;

    pub fn new(fs: f64) -> Self {
        let mut s = Self {
            fs,
            lines: std::array::from_fn(|_| DelayLine::new((Self::MAX_SECONDS + 0.01) * fs)),
            time: Glide::new(0.4, 0.08, fs),
            low_cut: [OnePole::default(); 2],
            high_cut: [OnePole::default(); 2],
            kind: DelayKind::Digital,
            phase: [0.0; 2],
        };
        s.set_kind(DelayKind::Digital);
        s
    }

    pub fn set_kind(&mut self, kind: DelayKind) {
        self.kind = kind;
        let (low, high) = match kind {
            DelayKind::Digital => (30.0, 14000.0),
            DelayKind::Analog => (90.0, 2400.0),
            DelayKind::Tape => (120.0, 4800.0),
        };
        self.low_cut.iter_mut().for_each(|f| f.set(low, self.fs));
        self.high_cut.iter_mut().for_each(|f| f.set(high, self.fs));
    }

    /// Só o sinal atrasado.
    pub fn process(&mut self, x: [f64; 2], seconds: f64, feedback: f64, duel: bool) -> [f64; 2] {
        let time = self.time.next(seconds);
        let wobble = if self.kind == DelayKind::Tape {
            // Wow e flutter da fita.
            for (p, hz) in self.phase.iter_mut().zip([0.7, 6.3]) {
                *p = (*p + hz / self.fs).fract();
            }
            0.0006 * (TAU * self.phase[0]).sin() + 0.00003 * (TAU * self.phase[1]).sin()
        } else {
            0.0
        };
        let d = (time + wobble).clamp(0.001, Self::MAX_SECONDS) * self.fs;

        let echo: [f64; 2] = std::array::from_fn(|c| {
            let y = self.low_cut[c].hp(self.high_cut[c].lp(self.lines[c].read(d)));
            if self.kind == DelayKind::Digital {
                y
            } else {
                y.tanh()
            }
        });
        let input = if duel {
            [
                0.5 * (x[0] + x[1]) + feedback * echo[1],
                feedback.max(0.5) * echo[0],
            ]
        } else {
            [x[0] + feedback * echo[0], x[1] + feedback * echo[1]]
        };
        self.lines[0].push(input[0]);
        self.lines[1].push(input[1]);
        echo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 48000.0;

    fn impulse_response(kind: DelayKind, duel: bool) -> Vec<[f64; 2]> {
        let mut d = Repente::new(FS);
        d.set_kind(kind);
        d.time.value = 0.25;
        (0..FS as usize)
            .map(|i| d.process([(i == 0) as u8 as f64; 2], 0.25, 0.5, duel))
            .collect()
    }

    fn energy(y: &[[f64; 2]], channel: usize, seconds: f64) -> f64 {
        let i = (seconds * FS) as usize;
        y[i - 50..i + 200].iter().map(|v| v[channel].powi(2)).sum()
    }

    #[test]
    fn repeats_land_on_time_and_fade() {
        let y = impulse_response(DelayKind::Digital, false);
        let peak = |from: usize, to: usize| {
            (from..to)
                .max_by(|&a, &b| y[a][0].abs().total_cmp(&y[b][0].abs()))
                .unwrap()
        };
        assert!(peak(0, 18000).abs_diff(12000) <= 1);
        assert!(peak(18000, 30000).abs_diff(24000) <= 2);
        assert!(energy(&y, 0, 0.5) < energy(&y, 0, 0.25));
    }

    #[test]
    fn duel_alternates_sides() {
        let y = impulse_response(DelayKind::Tape, true);
        assert!(energy(&y, 0, 0.25) > 100.0 * energy(&y, 1, 0.25));
        assert!(energy(&y, 1, 0.5) > 100.0 * energy(&y, 0, 0.5));
    }
}
