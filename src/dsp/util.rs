//! Blocos básicos: filtros, linha de atraso, suavização e sobreamostragem.

use std::f64::consts::PI;

/// Passa-baixas de um polo (TPT). `hp` devolve o complemento passa-altas.
#[derive(Clone, Copy, Default)]
pub struct OnePole {
    g: f64,
    s: f64,
}

impl OnePole {
    pub fn new(fc: f64, fs: f64) -> Self {
        let mut f = Self::default();
        f.set(fc, fs);
        f
    }

    pub fn set(&mut self, fc: f64, fs: f64) {
        let t = (PI * fc.min(fs * 0.45) / fs).tan();
        self.g = t / (1.0 + t);
    }

    pub fn lp(&mut self, x: f64) -> f64 {
        let v = (x - self.s) * self.g;
        let y = v + self.s;
        self.s = y + v;
        y
    }

    pub fn hp(&mut self, x: f64) -> f64 {
        x - self.lp(x)
    }
}

/// Biquad (fórmulas RBJ, forma direta II transposta).
#[derive(Clone, Copy)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    s: [f64; 2],
}

impl Biquad {
    fn from_coefs(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: b.map(|v| v / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
            s: [0.0; 2],
        }
    }

    pub fn lowpass(fc: f64, q: f64, fs: f64) -> Self {
        let w = 2.0 * PI * fc.min(fs * 0.45) / fs;
        let (c, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let b = (1.0 - c) / 2.0;
        Self::from_coefs([b, 2.0 * b, b], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
    }

    pub fn highpass(fc: f64, q: f64, fs: f64) -> Self {
        let w = 2.0 * PI * fc / fs;
        let (c, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let b = (1.0 + c) / 2.0;
        Self::from_coefs([b, -2.0 * b, b], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
    }

    pub fn peak(fc: f64, q: f64, db: f64, fs: f64) -> Self {
        let w = 2.0 * PI * fc / fs;
        let (c, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let g = 10f64.powf(db / 40.0);
        Self::from_coefs(
            [1.0 + alpha * g, -2.0 * c, 1.0 - alpha * g],
            [1.0 + alpha / g, -2.0 * c, 1.0 - alpha / g],
        )
    }

    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[0] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Valor que persegue o alvo a cada amostra, para volumes e chaves não estalarem.
#[derive(Clone, Copy)]
pub struct Glide {
    pub value: f64,
    k: f64,
}

impl Glide {
    pub fn new(value: f64, seconds: f64, fs: f64) -> Self {
        Self {
            value,
            k: 1.0 - (-1.0 / (seconds * fs)).exp(),
        }
    }

    pub fn next(&mut self, target: f64) -> f64 {
        self.value += (target - self.value) * self.k;
        self.value
    }
}

/// Linha de atraso circular. Leia antes de escrever: `tap(1)` é a última amostra escrita.
pub struct DelayLine {
    buf: Vec<f64>,
    pos: usize,
}

impl DelayLine {
    pub fn new(max_samples: f64) -> Self {
        Self {
            buf: vec![0.0; (max_samples as usize + 4).next_power_of_two()],
            pos: 0,
        }
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    pub fn push(&mut self, x: f64) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) & (self.buf.len() - 1);
    }

    pub fn tap(&self, n: usize) -> f64 {
        self.buf[self.pos.wrapping_sub(n) & (self.buf.len() - 1)]
    }

    /// Leitura fracionária com interpolação de Hermite. Exige `d >= 2`.
    pub fn read(&self, d: f64) -> f64 {
        let i = d as usize;
        let f = d - i as f64;
        let (ym, y0, y1, y2) = (
            self.tap(i - 1),
            self.tap(i),
            self.tap(i + 1),
            self.tap(i + 2),
        );
        let c1 = 0.5 * (y1 - ym);
        let c2 = ym - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
        let c3 = 0.5 * (y2 - ym) + 1.5 * (y0 - y1);
        ((c3 * f + c2) * f + c1) * f + y0
    }
}

/// Filtro de meia banda IIR polifásico (dois ramos de passa-tudos).
struct Halfband<const N: usize> {
    a: [f64; N],
    x: [f64; N],
    y: [f64; N],
}

impl<const N: usize> Halfband<N> {
    /// Projeto elíptico; `transition` é a largura da transição relativa à taxa alta.
    fn new(transition: f64) -> Self {
        let k = ((1.0 - transition * 2.0) * PI / 4.0).tan().powi(2);
        let root = (1.0 - k * k).powf(0.25);
        let e = 0.5 * (1.0 - root) / (1.0 + root);
        let e4 = e.powi(4);
        let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
        let order = (N * 2 + 1) as f64;
        let a = std::array::from_fn(|i| {
            let c = (i + 1) as f64;
            let (mut num, mut den) = (0.0, 0.5);
            for j in 0..12 {
                let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                num += sign * q.powi(j * (j + 1)) * ((2 * j + 1) as f64 * c * PI / order).sin();
                if j > 0 {
                    den += sign * q.powi(j * j) * ((2 * j) as f64 * c * PI / order).cos();
                }
            }
            let ww = (num * q.powf(0.25) / den).powi(2);
            let x = ((1.0 - ww * k) * (1.0 - ww / k)).sqrt() / (1.0 + ww);
            (1.0 - x) / (1.0 + x)
        });
        Self {
            a,
            x: [0.0; N],
            y: [0.0; N],
        }
    }

    fn run(&mut self, mut p: [f64; 2]) -> [f64; 2] {
        for i in 0..N {
            let v = &mut p[i % 2];
            let y = self.a[i] * (*v - self.y[i]) + self.x[i];
            self.x[i] = *v;
            self.y[i] = y;
            *v = y;
        }
        p
    }

    fn up(&mut self, x: f64) -> [f64; 2] {
        self.run([x, x])
    }

    fn down(&mut self, x: [f64; 2]) -> f64 {
        let p = self.run([x[1], x[0]]);
        0.5 * (p[0] + p[1])
    }
}

/// Sobreamostragem de 4x em volta dos estágios não lineares.
pub struct Oversampler {
    up1: Halfband<8>,
    up2: Halfband<4>,
    down2: Halfband<4>,
    down1: Halfband<8>,
}

impl Oversampler {
    pub const FACTOR: f64 = 4.0;

    pub fn new() -> Self {
        Self {
            up1: Halfband::new(0.04),
            up2: Halfband::new(0.24),
            down2: Halfband::new(0.24),
            down1: Halfband::new(0.04),
        }
    }

    pub fn process(&mut self, x: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
        let mid = self.up1.up(x).map(|m| {
            let hi = self.up2.up(m).map(&mut f);
            self.down2.down(hi)
        });
        self.down1.down(mid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::testing::{level_at, sine};

    #[test]
    fn oversampler_is_transparent_and_rejects_aliasing() {
        let fs = 48000.0;
        let x = sine(1000.0, 1.0, 0.5, fs);
        let mut os = Oversampler::new();
        let y: Vec<f64> = x.iter().map(|&v| os.process(v, |u| u)).collect();
        assert!(level_at(&y, 1000.0, fs).abs() < 0.05);

        // 7 kHz à quinta potência gera 21 kHz (legítimo) e 35 kHz, que sem sobreamostragem
        // dobraria para 13 kHz.
        let x = sine(7000.0, 1.0, 0.5, fs);
        let mut os = Oversampler::new();
        let y: Vec<f64> = x.iter().map(|&v| os.process(v, |u| u.powi(5))).collect();
        assert!(level_at(&y, 21000.0, fs) > -12.0);
        assert!(level_at(&y, 13000.0, fs) < -80.0);
    }
}
