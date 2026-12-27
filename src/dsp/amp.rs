//! TRIO ELÉTRICO: cabeçote valvulado na escola Orange (médios cheios, muito ganho em
//! cascata) e a caixa 4x12.

use super::util::{Biquad, OnePole};

/// Triodo 12AX7 em catodo comum: curva estática resolvida pelas equações de Koren sobre a
/// reta de carga, com a corrente de grade carregando o capacitor de acoplamento.
struct Triode {
    table: Vec<f64>,
    coupling: OnePole,
    charge: f64,
    charge_k: f64,
    discharge_k: f64,
    miller: OnePole,
}

impl Triode {
    const RANGE: f64 = 20.0;
    const POINTS: usize = 4096;
    const SUPPLY: f64 = 300.0;
    const R_PLATE: f64 = 100e3;
    const R_GRID: f64 = 68e3;

    fn new(bias: f64, coupling_hz: f64, miller_hz: f64, fs: f64) -> Self {
        let quiescent = Self::plate_voltage(-bias);
        let table = (0..=Self::POINTS)
            .map(|i| {
                let v = (i as f64 / Self::POINTS as f64 * 2.0 - 1.0) * Self::RANGE;
                Self::plate_voltage(Self::grid_voltage(v - bias)) - quiescent
            })
            .collect();
        Self {
            table,
            coupling: OnePole::new(coupling_hz, fs),
            charge: 0.0,
            charge_k: 1.0 / (0.004 * fs),
            discharge_k: 1.0 / (0.030 * fs),
            miller: OnePole::new(miller_hz, fs),
        }
    }

    /// Grade positiva conduz e achata o sinal através do resistor em série.
    fn grid_voltage(source: f64) -> f64 {
        if source <= 0.0 {
            return source;
        }
        let (mut lo, mut hi) = (0.0, source);
        for _ in 0..40 {
            let v = 0.5 * (lo + hi);
            if v + 6e-4 * v.powf(1.5) * Self::R_GRID > source {
                hi = v;
            } else {
                lo = v;
            }
        }
        lo
    }

    fn plate_voltage(vgk: f64) -> f64 {
        const MU: f64 = 100.0;
        const EX: f64 = 1.4;
        const KG1: f64 = 1060.0;
        const KP: f64 = 600.0;
        const KVB: f64 = 300.0;
        let (mut lo, mut hi) = (0.0, Self::SUPPLY);
        for _ in 0..40 {
            let vp = 0.5 * (lo + hi);
            let e1 = vp / KP
                * (KP * (1.0 / MU + vgk / (KVB + vp * vp).sqrt()))
                    .exp()
                    .ln_1p();
            let ip = 2.0 * e1.powf(EX) / KG1;
            if vp + ip * Self::R_PLATE > Self::SUPPLY {
                hi = vp;
            } else {
                lo = vp;
            }
        }
        lo
    }

    fn process(&mut self, x: f64) -> f64 {
        let v = self.coupling.hp(x) - self.charge;
        // Bloqueio: picos positivos carregam o capacitor depressa, que descarrega devagar.
        self.charge += (v - 1.5).max(0.0) * self.charge_k - self.charge * self.discharge_k;

        let p = ((v / Self::RANGE + 1.0) * 0.5).clamp(0.0, 1.0) * Self::POINTS as f64;
        let i = (p as usize).min(Self::POINTS - 1);
        let y = self.table[i] + (self.table[i + 1] - self.table[i]) * (p - i as f64);
        self.miller.lp(y)
    }
}

/// Tone stack passivo FMV exato (Yeh & Smith, DAFx-06), com resistor de
/// inclinação baixo para manter os médios cheios.
#[derive(Default)]
struct ToneStack {
    b: [f64; 4],
    a: [f64; 4],
    s: [f64; 3],
}

impl ToneStack {
    fn set(&mut self, bass: f64, mid: f64, treble: f64, fs: f64) {
        const R1: f64 = 250e3;
        const R2: f64 = 1e6;
        const R3: f64 = 25e3;
        const R4: f64 = 33e3;
        const C1: f64 = 470e-12;
        const C2: f64 = 22e-9;
        const C3: f64 = 22e-9;
        const C: f64 = C1 * C2 * C3;
        let (t, m, m2) = (treble, mid, mid * mid);
        let l = (3.4 * bass).exp_m1() / 3.4f64.exp_m1(); // potenciômetro logarítmico
        let lm = l * m;

        let b1 = t * C1 * R1 + m * C3 * R3 + l * (C1 + C2) * R2 + (C1 + C2) * R3;
        let b2 = t * C1 * (C2 + C3) * R1 * R4 - m2 * (C1 + C2) * C3 * R3 * R3
            + m * C3 * R3 * (C1 * R1 + (C1 + C2) * R3)
            + l * C1 * R2 * (C2 * R1 + (C2 + C3) * R4)
            + lm * (C1 + C2) * C3 * R2 * R3
            + C1 * R3 * (C2 * R1 + (C2 + C3) * R4);
        let shared = lm * C * R2 * R3 * (R1 + R4) + (m - m2) * C * R3 * R3 * (R1 + R4);
        let b3 = shared + t * (1.0 - m) * C * R1 * R3 * R4 + t * l * C * R1 * R2 * R4;
        let a1 = C1 * R1 + (C1 + C2) * R3 + (C2 + C3) * R4 + m * C3 * R3 + l * (C1 + C2) * R2;
        let a2 = m * C3 * R3 * (C1 * R1 - C2 * R4 + (C1 + C2) * R3) + lm * (C1 + C2) * C3 * R2 * R3
            - m2 * (C1 + C2) * C3 * R3 * R3
            + l * R2 * (C1 * C2 * (R1 + R4) + (C1 + C2) * C3 * R4)
            + C1 * (C2 + C3) * R1 * R4
            + C1 * C2 * R3 * (R1 + R4)
            + (C1 + C2) * C3 * R3 * R4;
        let a3 = shared + (1.0 - m) * C * R1 * R3 * R4 + l * C * R1 * R2 * R4;

        // Transformação bilinear.
        let k = 2.0 * fs;
        let (k2, k3) = (k * k, k * k * k);
        let map = |c0: f64, c1: f64, c2: f64, c3: f64| {
            let (c1, c2, c3) = (c1 * k, c2 * k2, c3 * k3);
            [
                c0 + c1 + c2 + c3,
                3.0 * c0 + c1 - c2 - 3.0 * c3,
                3.0 * c0 - c1 - c2 + 3.0 * c3,
                c0 - c1 + c2 - c3,
            ]
        };
        let a = map(1.0, a1, a2, a3);
        self.a = a.map(|v| v / a[0]);
        self.b = map(0.0, b1, b2, b3).map(|v| v / a[0]);
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[1] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[2] * y + self.s[2];
        self.s[2] = self.b[3] * x - self.a[3] * y;
        y
    }
}

/// Pré, tone stack e potência. Roda na taxa sobreamostrada.
pub struct Amp {
    fs: f64,
    stages: [Triode; 3],
    bright: OnePole,
    tone: ToneStack,
    sag: f64,
    sag_k: [f64; 2],
    transformer_hp: OnePole,
    transformer_lp: OnePole,
}

impl Amp {
    pub fn new(fs: f64) -> Self {
        Self {
            fs,
            stages: [
                Triode::new(1.3, 20.0, 14000.0, fs),
                Triode::new(1.3, 50.0, 11000.0, fs),
                Triode::new(1.8, 70.0, 9000.0, fs), // mais fria: corta assimétrico
            ],
            bright: OnePole::new(1500.0, fs),
            tone: ToneStack::default(),
            sag: 0.0,
            sag_k: [1.0 / (0.010 * fs), 1.0 / (0.120 * fs)],
            transformer_hp: OnePole::new(45.0, fs),
            transformer_lp: OnePole::new(9000.0, fs),
        }
    }

    pub fn set_tone(&mut self, bass: f64, mid: f64, treble: f64) {
        self.tone.set(bass, mid, treble, self.fs);
    }

    /// Entrada em volts, saída normalizada (a potência satura perto de 1).
    pub fn process(&mut self, x: f64, gain: f64, master: f64) -> f64 {
        let v1 = self.stages[0].process(x);
        let g = 0.004 + 0.996 * gain.powi(3);
        let bright = 0.15 * g.sqrt() * (1.0 - g) * self.bright.hp(v1);
        let v2 = self.stages[1].process(0.30 * (g * v1 + bright));
        let v3 = self.stages[2].process(0.05 * v2);
        let toned = self.tone.process(v3);

        let drive = 0.09 * master * master * toned / (1.0 + 0.5 * self.sag);
        let y = drive / (1.0 + drive.abs().powf(2.5)).powf(0.4);
        let level = y.abs();
        self.sag += (level - self.sag) * self.sag_k[(level < self.sag) as usize];
        self.transformer_lp.lp(self.transformer_hp.hp(y))
    }
}

/// Caixa 4x12 fechada com microfone dinâmico, aproximada por equalização.
pub struct Cabinet([Biquad; 7]);

impl Cabinet {
    pub fn new(fs: f64) -> Self {
        Self([
            Biquad::highpass(78.0, 0.9, fs),
            Biquad::peak(125.0, 1.2, 3.5, fs),
            Biquad::peak(430.0, 1.0, -3.0, fs),
            Biquad::peak(2400.0, 1.1, 5.0, fs),
            Biquad::peak(3700.0, 3.0, -2.5, fs),
            Biquad::lowpass(4900.0, 1.1, fs),
            Biquad::lowpass(5600.0, 0.6, fs),
        ])
    }

    pub fn process(&mut self, x: f64) -> f64 {
        self.0.iter_mut().fold(x, |v, f| f.process(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::testing::{level_at, sine};

    const FS: f64 = 192000.0;

    #[test]
    fn triode_gain_matches_datasheet() {
        // 12AX7 com 100k de placa e catodo desacoplado: ganho entre 50 e 70.
        let mut t = Triode::new(1.3, 20.0, 20000.0, FS);
        let y: Vec<f64> = sine(1000.0, 0.01, 0.2, FS)
            .iter()
            .map(|&x| t.process(x))
            .collect();
        let gain = 10f64.powf((level_at(&y, 1000.0, FS) + 40.0) / 20.0);
        assert!((50.0..70.0).contains(&gain), "ganho {gain}");
    }

    #[test]
    fn tone_controls_move_their_own_band() {
        let gain = |b: f64, m: f64, t: f64, f: f64| {
            let mut s = ToneStack::default();
            s.set(b, m, t, FS);
            let y: Vec<f64> = sine(f, 1.0, 0.3, FS)
                .iter()
                .map(|&x| s.process(x))
                .collect();
            level_at(&y[y.len() / 2..], f, FS)
        };
        assert!(gain(1.0, 0.5, 0.5, 80.0) > gain(0.0, 0.5, 0.5, 80.0) + 6.0);
        assert!(gain(0.5, 1.0, 0.5, 800.0) > gain(0.5, 0.0, 0.5, 800.0) + 6.0);
        assert!(gain(0.5, 0.5, 1.0, 5000.0) > gain(0.5, 0.5, 0.0, 5000.0) + 6.0);
    }
}
