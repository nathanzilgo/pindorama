//! CATEDRAL: reverb estéreo com mola, placa e salão.

use super::util::{DelayLine, OnePole};
use nice_plug::prelude::Enum;
use std::f64::consts::TAU;

#[derive(Clone, Copy, PartialEq, Enum)]
pub enum ReverbKind {
    #[id = "spring"]
    #[name = "MOLA"]
    Spring,
    #[id = "plate"]
    #[name = "PLACA"]
    Plate,
    #[id = "hall"]
    #[name = "SALÃO"]
    Hall,
}

/// Passa-tudo de Schroeder, usado para difundir a entrada.
struct Diffuser {
    line: DelayLine,
    len: usize,
    g: f64,
}

impl Diffuser {
    fn new(seconds: f64, g: f64, fs: f64) -> Self {
        Self {
            line: DelayLine::new(seconds * fs),
            len: (seconds * fs) as usize,
            g,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let d = self.line.tap(self.len);
        let v = x - self.g * d;
        self.line.push(v);
        d + self.g * v
    }
}

/// Rede de oito atrasos realimentados por uma matriz de Hadamard: placa e salão.
struct Tank {
    fs: f64,
    predelay: DelayLine,
    diffusers: [Diffuser; 4],
    lines: [DelayLine; 8],
    damping: [OnePole; 8],
    low_cut: [OnePole; 2],
    phase: f64,
}

impl Tank {
    /// Atrasos da placa; o salão usa os mesmos, esticados.
    const TIMES: [f64; 8] = [
        0.01137, 0.01391, 0.01709, 0.01993, 0.02339, 0.02713, 0.03181, 0.03727,
    ];
    const HALL_STRETCH: f64 = 2.35;

    fn new(fs: f64) -> Self {
        Self {
            fs,
            predelay: DelayLine::new(0.03 * fs),
            diffusers: [
                (0.0047, 0.75),
                (0.0036, 0.75),
                (0.0127, 0.62),
                (0.0093, 0.62),
            ]
            .map(|(t, g)| Diffuser::new(t, g, fs)),
            lines: Self::TIMES.map(|t| DelayLine::new((t * Self::HALL_STRETCH + 0.002) * fs)),
            damping: [OnePole::default(); 8],
            low_cut: [OnePole::new(110.0, fs); 2],
            phase: 0.0,
        }
    }

    fn clear(&mut self) {
        self.predelay.clear();
        self.diffusers.iter_mut().for_each(|d| d.line.clear());
        self.lines.iter_mut().for_each(DelayLine::clear);
    }

    fn set_damping(&mut self, hz: f64) {
        self.damping.iter_mut().for_each(|f| f.set(hz, self.fs));
    }

    fn process(&mut self, x: f64, hall: bool, rt60: f64) -> [f64; 2] {
        let (stretch, predelay) = if hall {
            (Self::HALL_STRETCH, 0.024)
        } else {
            (1.0, 0.004)
        };
        let delayed = self.predelay.tap((predelay * self.fs) as usize);
        self.predelay.push(x);
        let input = self.diffusers.iter_mut().fold(delayed, |v, d| d.process(v));

        self.phase = (self.phase + 0.63 / self.fs).fract();
        let mut v: [f64; 8] = std::array::from_fn(|i| {
            let wander = 0.00016 * (TAU * (self.phase + i as f64 / 8.0)).sin();
            let seconds = Self::TIMES[i] * stretch;
            let g = 10f64.powf(-3.0 * seconds / rt60);
            g * self.damping[i].lp(self.lines[i].read((seconds + wander) * self.fs))
        });
        let mut out = [0.0; 2];
        for (i, s) in v.iter().enumerate() {
            out[i % 2] += if i % 4 < 2 { *s } else { -*s };
        }

        for half in [1, 2, 4] {
            for i in (0..8).filter(|i| i & half == 0) {
                (v[i], v[i + half]) = (v[i] + v[i + half], v[i] - v[i + half]);
            }
        }
        for (line, s) in self.lines.iter_mut().zip(v) {
            line.push(input + s / 8f64.sqrt());
        }
        // Compensa a energia que se acumula nos decaimentos longos.
        let level = 0.55 * (stretch / rt60.max(0.3)).sqrt();
        std::array::from_fn(|c| level * self.low_cut[c].hp(out[c]))
    }
}

/// Uma mola: cascata de passa-tudos que atrasa mais os agudos (o "pingo") dentro do laço.
struct Spring {
    /// Estado dos passa-tudos em anel: [seção][amostra].
    x: Vec<[f64; Self::SECTIONS]>,
    y: Vec<[f64; Self::SECTIONS]>,
    pos: usize,
    line: DelayLine,
    seconds: f64,
    fs: f64,
    high_cut: [OnePole; 3],
    low_cut: OnePole,
}

impl Spring {
    const SECTIONS: usize = 48;
    const A: f64 = 0.62;

    fn new(seconds: f64, fs: f64) -> Self {
        let stretch = (fs / (2.0 * 4300.0)).round() as usize;
        Self {
            x: vec![[0.0; Self::SECTIONS]; stretch],
            y: vec![[0.0; Self::SECTIONS]; stretch],
            pos: 0,
            line: DelayLine::new(seconds * fs),
            seconds,
            fs,
            high_cut: [OnePole::new(4000.0, fs); 3],
            low_cut: OnePole::new(130.0, fs),
        }
    }

    fn clear(&mut self) {
        self.x.fill([0.0; Self::SECTIONS]);
        self.y.fill([0.0; Self::SECTIONS]);
        self.line.clear();
    }

    fn process(&mut self, x: f64, rt60: f64) -> f64 {
        let g = 10f64.powf(-3.0 * self.seconds / rt60);
        let mut v = x - g * self.line.tap((self.seconds * self.fs) as usize);
        let (xs, ys) = (&mut self.x[self.pos], &mut self.y[self.pos]);
        for i in 0..Self::SECTIONS {
            let y = Self::A * (v - ys[i]) + xs[i];
            xs[i] = v;
            ys[i] = y;
            v = y;
        }
        self.pos = (self.pos + 1) % self.x.len();
        let y = self.high_cut.iter_mut().fold(v, |v, f| f.lp(v));
        let y = self.low_cut.hp(y);
        self.line.push(y);
        y
    }
}

pub struct Catedral {
    kind: ReverbKind,
    tank: Tank,
    springs: [Spring; 2],
    spring_tone: [OnePole; 2],
    fs: f64,
}

impl Catedral {
    pub fn new(fs: f64) -> Self {
        Self {
            kind: ReverbKind::Plate,
            tank: Tank::new(fs),
            springs: [Spring::new(0.0367, fs), Spring::new(0.0451, fs)],
            spring_tone: [OnePole::default(); 2],
            fs,
        }
    }

    pub fn set(&mut self, kind: ReverbKind, tone: f64) {
        if kind != self.kind {
            self.kind = kind;
            self.tank.clear();
            self.springs.iter_mut().for_each(Spring::clear);
        }
        let max = if kind == ReverbKind::Hall {
            9000.0
        } else {
            14000.0
        };
        self.tank
            .set_damping(1200.0 * f64::powf(max / 1200.0, tone));
        let spring_hz = 900.0 * 8f64.powf(tone);
        self.spring_tone
            .iter_mut()
            .for_each(|f| f.set(spring_hz, self.fs));
    }

    /// Tempo de decaimento (RT60) em segundos para o botão de 0 a 1.
    pub fn rt60(kind: ReverbKind, decay: f64) -> f64 {
        let (min, max) = match kind {
            ReverbKind::Spring => (0.8, 4.5),
            ReverbKind::Plate => (0.5, 6.0),
            ReverbKind::Hall => (1.0, 12.0),
        };
        min * f64::powf(max / min, decay)
    }

    /// Só o sinal reverberado.
    pub fn process(&mut self, x: [f64; 2], decay: f64) -> [f64; 2] {
        let mono = 0.5 * (x[0] + x[1]);
        let rt60 = Self::rt60(self.kind, decay);
        if self.kind == ReverbKind::Spring {
            let [a, b] = [0, 1].map(|i| {
                let y = self.springs[i].process(mono, rt60);
                self.spring_tone[i].lp(y)
            });
            [0.9 * a + 0.35 * b, 0.35 * a - 0.9 * b]
        } else {
            self.tank.process(mono, self.kind == ReverbKind::Hall, rt60)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_time_matches_the_knob() {
        let fs = 48000.0;
        for kind in [ReverbKind::Spring, ReverbKind::Plate, ReverbKind::Hall] {
            let mut r = Catedral::new(fs);
            r.set(kind, 1.0);
            let rt60 = Catedral::rt60(kind, 0.5);
            let y: Vec<f64> = (0..(fs * rt60) as usize)
                .map(|i| r.process([(i == 0) as u8 as f64; 2], 0.5)[0])
                .collect();
            let window = (0.1 * fs) as usize;
            let db = |t: f64| {
                let i = (t * rt60 * fs) as usize;
                10.0 * y[i..i + window].iter().map(|v| v * v).sum::<f64>().log10()
            };
            // De 20% a 80% do RT60 a queda ideal é de 36 dB; o amortecimento só acelera.
            let drop = db(0.2) - db(0.8);
            assert!((32.0..60.0).contains(&drop), "queda de {drop:.1} dB");
        }
    }
}
