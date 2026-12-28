//! Afinador cromático: o áudio deixa as últimas amostras aqui e a interface mede a nota.

use super::util::OnePole;
use atomic_float::AtomicF32;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Bem mais que uma medida, para a escrita nunca alcançar o trecho que está sendo lido.
const RING: usize = 8192;
/// Amostras comparadas a cada atraso, e o maior atraso: cerca de 27 Hz.
const WINDOW: usize = 1200;
const MAX_LAG: usize = 450;

/// As últimas amostras da guitarra, em taxa reduzida.
pub struct Ear {
    ring: [AtomicF32; RING],
    end: AtomicUsize,
    rate: AtomicF32,
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            ring: std::array::from_fn(|_| AtomicF32::new(0.0)),
            end: AtomicUsize::new(0),
            rate: AtomicF32::new(12000.0),
        }
    }
}

impl Ear {
    /// Quantas amostras já chegaram; parado, o áudio também está.
    pub fn heard(&self) -> usize {
        self.end.load(Ordering::Acquire)
    }

    /// Frequência da corda que está soando, se houver uma clara.
    pub fn pitch(&self) -> Option<f64> {
        let start = self.heard().checked_sub(WINDOW + MAX_LAG)?;
        let x: Vec<f64> = (start..start + WINDOW + MAX_LAG)
            .map(|i| self.ring[i % RING].load(Ordering::Relaxed) as f64)
            .collect();
        Some(self.rate.load(Ordering::Relaxed) as f64 / period(&x)?)
    }
}

/// Lado do áudio: filtra, reduz a taxa para perto de 12 kHz e guarda no [`Ear`].
pub struct Feeder {
    step: usize,
    count: usize,
    filters: [OnePole; 2],
}

impl Feeder {
    pub fn new(fs: f64, ear: &Ear) -> Self {
        let step = (fs / 12000.0).round().max(1.0) as usize;
        ear.rate.store((fs / step as f64) as f32, Ordering::Relaxed);
        Self {
            step,
            count: 0,
            filters: [OnePole::new(1200.0, fs); 2],
        }
    }

    pub fn push(&mut self, x: f64, ear: &Ear) {
        let y = self.filters.iter_mut().fold(x, |x, f| f.lp(x));
        self.count += 1;
        if self.count == self.step {
            self.count = 0;
            let end = ear.end.load(Ordering::Relaxed);
            ear.ring[end % RING].store(y as f32, Ordering::Relaxed);
            ear.end.store(end + 1, Ordering::Release);
        }
    }
}

/// Período em amostras, pela autocorrelação normalizada (método de McLeod).
fn period(x: &[f64]) -> Option<f64> {
    let mean = x.iter().sum::<f64>() / x.len() as f64;
    let x: Vec<f64> = x.iter().map(|v| v - mean).collect();
    let power = x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64;
    // Abaixo de -66 dB é chiado ou zumbido da rede, não corda.
    if power.sqrt() < 5e-4 {
        return None;
    }
    let likeness: Vec<f64> = (0..MAX_LAG)
        .map(|lag| {
            let pairs = x[..WINDOW].iter().zip(&x[lag..]);
            let (same, energy) = pairs.fold((0.0, 0.0), |(s, e), (a, b)| {
                (s + 2.0 * a * b, e + a * a + b * b)
            });
            same / energy
        })
        .collect();

    let is_peak = |i: usize| {
        i > 0 && i + 1 < MAX_LAG && likeness[i] > likeness[i - 1] && likeness[i] >= likeness[i + 1]
    };
    // Posição e altura do topo, que quase sempre cai entre duas amostras.
    let top = |i: usize| {
        let (a, b, c) = (likeness[i - 1], likeness[i], likeness[i + 1]);
        let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
        (i as f64 + shift, b - 0.25 * (a - c) * shift)
    };
    // O pico no atraso zero não conta: começa depois que a curva fica negativa.
    let first = likeness.iter().position(|v| *v < 0.0)?;
    let peaks = (first..MAX_LAG).filter(|&i| is_peak(i)).map(top);
    let best = peaks.clone().map(|(_, height)| height).fold(0.0, f64::max);
    if best < 0.9 {
        return None;
    }
    // O primeiro pico quase tão alto quanto o maior é o período; os outros são múltiplos.
    let (mut period, _) = peaks.clone().find(|(_, height)| *height > 0.85 * best)?;
    // Medir vários períodos de uma vez divide o erro pelo número deles.
    for n in 2.. {
        let guess = (n as f64 * period).round() as usize;
        let Some(i) = (guess - 1..=guess + 1).find(|&i| is_peak(i)) else {
            break;
        };
        period = top(i).0 / n as f64;
    }
    Some(period)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn hear(fs: f64, signal: impl Fn(f64) -> f64) -> Option<f64> {
        let ear = Ear::default();
        let mut feeder = Feeder::new(fs, &ear);
        for i in 0..(0.4 * fs) as usize {
            feeder.push(signal(i as f64 / fs), &ear);
        }
        ear.pitch()
    }

    #[test]
    fn every_note_reads_within_a_cent() {
        let mut worst = 0f64;
        for fs in [44100.0, 48000.0, 96000.0, 192000.0] {
            // Do si grave de um baixo de cinco cordas ao mi da 24ª casa, meio fora de tom.
            for note in 23..=88 {
                let freq = 440.0 * ((note as f64 - 69.0 + 0.17) / 12.0).exp2();
                // Corda decaindo, com o segundo harmônico mais forte que a fundamental.
                let string = |t: f64| {
                    let partial = |n: f64, a: f64| a * (TAU * freq * n * t + n).sin();
                    let sum = partial(1.0, 0.5)
                        + partial(2.0, 0.8)
                        + partial(3.0, 0.4)
                        + partial(4.0, 0.2);
                    0.05 * (-2.0 * t).exp() * sum
                };
                let heard = hear(fs, string).unwrap_or_else(|| panic!("nota {note} a {fs} Hz"));
                let cents = 1200.0 * (heard / freq).log2();
                assert!(cents.abs() < 1.0, "nota {note} a {fs} Hz: {cents:.2} cents");
                worst = worst.max(cents.abs());
            }
        }
        println!("maior erro do afinador: {worst:.3} cent");
    }

    #[test]
    fn silence_and_hiss_are_not_notes() {
        assert_eq!(hear(48000.0, |_| 0.0), None);
        let hiss = |t: f64| ((t * 48000.0).round() * 12.9898).sin() * 43758.5453 % 1.0 * 0.1;
        assert_eq!(hear(48000.0, hiss), None);
    }
}
