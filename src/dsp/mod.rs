//! Cadeia de sinal completa.
//!
//! entrada → TROPICÁLIA → MANGUEBEAT → TRIO ELÉTRICO → CALÇADÃO → REPENTE → CATEDRAL

mod amp;
mod fuzz;
mod modulation;
mod reverb;
mod util;

use amp::{Amp, Cabinet};
use fuzz::{Manguebeat, Tropicalia};
use modulation::Calcadao;
pub use modulation::{DelayKind, Repente};
use reverb::Catedral;
pub use reverb::ReverbKind;
use util::{Glide, Oversampler};

/// Posição de todos os controles. Os botões vão de 0 a 1, exceto onde indicado.
#[derive(Clone, Copy)]
pub struct Settings {
    pub input: f64,  // ganho linear
    pub output: f64, // ganho linear

    pub tropicalia_on: bool,
    pub tropicalia_fuzz: f64,
    pub tropicalia_volume: f64,

    pub mangue_on: bool,
    pub mangue_sustain: f64,
    pub mangue_tone: f64,
    pub mangue_volume: f64,

    pub amp_gain: f64,
    pub amp_bass: f64,
    pub amp_mid: f64,
    pub amp_treble: f64,
    pub amp_master: f64,
    pub cabinet_on: bool,

    pub calcadao_on: bool,
    pub calcadao_rate: f64, // Hz
    pub calcadao_depth: f64,
    pub calcadao_mix: f64,

    pub repente_on: bool,
    pub repente_kind: DelayKind,
    pub repente_time: f64, // segundos
    pub repente_feedback: f64,
    pub repente_mix: f64,
    pub repente_duel: bool,

    pub catedral_on: bool,
    pub catedral_kind: ReverbKind,
    pub catedral_decay: f64,
    pub catedral_tone: f64,
    pub catedral_mix: f64,
}

impl Settings {
    /// Aproxima os botões contínuos do alvo e copia o resto.
    fn approach(&mut self, target: &Settings, k: f64) {
        let old = *self;
        *self = *target;
        macro_rules! glide {
            ($($field:ident)*) => {
                $(self.$field = old.$field + (target.$field - old.$field) * k;)*
            };
        }
        glide!(input output tropicalia_fuzz tropicalia_volume mangue_sustain mangue_tone
            mangue_volume amp_gain amp_bass amp_mid amp_treble amp_master calcadao_rate
            calcadao_depth calcadao_mix repente_feedback repente_mix catedral_decay
            catedral_tone catedral_mix);
    }
}

/// Liga/desliga de cada bloco, sempre com fusão curta para não estalar.
struct Switches {
    tropicalia: Glide,
    mangue: Glide,
    cabinet: Glide,
    calcadao: Glide,
    repente: Glide,
    catedral: Glide,
}

pub struct Engine {
    /// Taxa sobreamostrada.
    high: f64,
    now: Settings,
    glide_k: f64,
    counter: usize,
    noise: u32,
    oversampler: Oversampler,
    tropicalia: Tropicalia,
    mangue: Manguebeat,
    amp: Amp,
    cabinet: Cabinet,
    calcadao: Calcadao,
    repente: Repente,
    catedral: Catedral,
    switches: Switches,
}

/// De quantas em quantas amostras os controles são atualizados.
const CONTROL_PERIOD: usize = 16;

/// Abaixo disto uma chave conta como desligada de vez.
const OFF: f64 = 1e-4;

impl Engine {
    pub fn new(fs: f64, settings: &Settings) -> Self {
        let high = fs * Oversampler::FACTOR;
        let switch = |on: bool| Glide::new(on as u8 as f64, 0.004, fs);
        Self {
            high,
            now: *settings,
            glide_k: 1.0 - (-(CONTROL_PERIOD as f64) / (0.015 * fs)).exp(),
            counter: 0,
            noise: 1,
            oversampler: Oversampler::new(),
            tropicalia: Tropicalia::new(high, settings.tropicalia_fuzz),
            mangue: Manguebeat::new(high),
            amp: Amp::new(high),
            cabinet: Cabinet::new(fs),
            calcadao: Calcadao::new(fs),
            repente: Repente::new(fs),
            catedral: Catedral::new(fs),
            switches: Switches {
                tropicalia: switch(settings.tropicalia_on),
                mangue: switch(settings.mangue_on),
                cabinet: switch(settings.cabinet_on),
                calcadao: switch(settings.calcadao_on),
                repente: switch(settings.repente_on),
                catedral: switch(settings.catedral_on),
            },
        }
    }

    fn update_controls(&mut self, target: &Settings) {
        let old_fuzz = self.now.tropicalia_fuzz;
        self.now.approach(target, self.glide_k);
        // Girar o fuzz recarrega um capacitor do circuito e estala. Com o pedal desligando o
        // botão fica parado; desligado de vez, pula para o valor em que vai acordar.
        if self.switches.tropicalia.value <= OFF {
            self.now.tropicalia_fuzz = target.tropicalia_fuzz;
        } else if !target.tropicalia_on {
            self.now.tropicalia_fuzz = old_fuzz;
        }
        let s = &self.now;
        self.amp.set_tone(s.amp_bass, s.amp_mid, s.amp_treble);
        self.repente.set_kind(s.repente_kind);
        self.catedral.set(s.catedral_kind, s.catedral_tone);
    }

    pub fn process(&mut self, x: f64, target: &Settings) -> [f64; 2] {
        if self.counter == 0 {
            self.update_controls(target);
        }
        self.counter = (self.counter + 1) % CONTROL_PERIOD;
        let s = self.now;

        // Ruído a -360 dB: impede números desnormalizados nas caudas dos filtros e continua
        // inaudível mesmo com os ~200 dB de ganho dos dois fuzzes e do amp no máximo.
        self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = x * s.input + (self.noise as f64 / u32::MAX as f64 - 0.5) * 1e-18;

        // Pedal desligado de vez não gasta CPU. Ao voltar, começa em repouso: com a carga
        // antiga nos capacitores ele daria um estalo.
        let sw = &mut self.switches;
        if s.tropicalia_on && sw.tropicalia.value <= OFF {
            self.tropicalia = Tropicalia::new(self.high, s.tropicalia_fuzz);
        }
        if s.mangue_on && sw.mangue.value <= OFF {
            self.mangue = Manguebeat::new(self.high);
        }
        let trop_on = sw.tropicalia.next(s.tropicalia_on as u8 as f64);
        let mangue_on = sw.mangue.next(s.mangue_on as u8 as f64);
        let (tropicalia, mangue, amp) = (&mut self.tropicalia, &mut self.mangue, &mut self.amp);
        let y = self.oversampler.process(x, |mut v| {
            if trop_on > OFF {
                let wet = tropicalia.process(v, s.tropicalia_fuzz);
                v += trop_on * (0.15 * s.tropicalia_volume.powi(2) * wet - v);
            }
            if mangue_on > OFF {
                let wet = mangue.process(v, s.mangue_sustain, s.mangue_tone);
                v += mangue_on * (3.2 * s.mangue_volume.powi(2) * wet - v);
            }
            amp.process(v, s.amp_gain, s.amp_master)
        });

        let cab_on = sw.cabinet.next(s.cabinet_on as u8 as f64);
        let y = 0.5 * (y + cab_on * (self.cabinet.process(y) - y));

        let on = sw.calcadao.next(s.calcadao_on as u8 as f64);
        let chorus = self
            .calcadao
            .process(y, s.calcadao_rate, s.calcadao_depth, s.calcadao_mix);
        let y = chorus.map(|c| y + on * (c - y));

        // Delay e reverb: a chave corta só o envio, então as caudas terminam sozinhas.
        let on = sw.repente.next(s.repente_on as u8 as f64);
        let echo = self.repente.process(
            y.map(|v| v * on),
            s.repente_time,
            s.repente_feedback,
            s.repente_duel,
        );
        let y = blend(y, echo, s.repente_mix, on);

        let on = sw.catedral.next(s.catedral_on as u8 as f64);
        let tail = self.catedral.process(y.map(|v| v * on), s.catedral_decay);
        let y = blend(y, tail, s.catedral_mix, on);

        y.map(|v| v * s.output)
    }
}

/// Até 50% só soma o efeito; depois disso o sinal seco vai saindo.
fn blend(dry: [f64; 2], wet: [f64; 2], mix: f64, on: f64) -> [f64; 2] {
    let dry_gain = 1.0 - on * (1.0 - (2.0 - 2.0 * mix).min(1.0));
    let wet_gain = (2.0 * mix).min(1.0);
    std::array::from_fn(|c| dry_gain * dry[c] + wet_gain * wet[c])
}

#[cfg(test)]
pub mod testing {
    use std::f64::consts::TAU;

    pub fn sine(freq: f64, amp: f64, seconds: f64, fs: f64) -> Vec<f64> {
        (0..(seconds * fs) as usize)
            .map(|i| amp * (TAU * freq * i as f64 / fs).sin())
            .collect()
    }

    /// Amplitude em dB da componente em `freq` (projeção com janela de Hann).
    pub fn level_at(y: &[f64], freq: f64, fs: f64) -> f64 {
        let n = y.len() as f64;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            let w = 1.0 - (TAU * i as f64 / n).cos();
            let p = TAU * freq * i as f64 / fs;
            re += w * v * p.cos();
            im += w * v * p.sin();
        }
        20.0 * (2.0 / n * re.hypot(im)).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::sine;
    use super::*;

    fn settings() -> Settings {
        Settings {
            input: 1.0,
            output: 1.0,
            tropicalia_on: false,
            tropicalia_fuzz: 0.7,
            tropicalia_volume: 0.5,
            mangue_on: false,
            mangue_sustain: 0.6,
            mangue_tone: 0.5,
            mangue_volume: 0.5,
            amp_gain: 0.5,
            amp_bass: 0.5,
            amp_mid: 0.6,
            amp_treble: 0.5,
            amp_master: 0.5,
            cabinet_on: true,
            calcadao_on: false,
            calcadao_rate: 0.6,
            calcadao_depth: 0.5,
            calcadao_mix: 0.6,
            repente_on: false,
            repente_kind: DelayKind::Digital,
            repente_time: 0.38,
            repente_feedback: 0.35,
            repente_mix: 0.3,
            repente_duel: false,
            catedral_on: false,
            catedral_kind: ReverbKind::Plate,
            catedral_decay: 0.4,
            catedral_tone: 0.6,
            catedral_mix: 0.25,
        }
    }

    fn rms_db(y: &[[f64; 2]]) -> f64 {
        let sum: f64 = y.iter().map(|v| v[0] * v[0]).sum();
        10.0 * (sum / y.len() as f64).log10()
    }

    fn run(s: &Settings, x: &[f64], fs: f64) -> Vec<[f64; 2]> {
        let mut e = Engine::new(fs, s);
        x.iter().map(|&v| e.process(v, s)).collect()
    }

    #[test]
    fn stays_finite_and_bounded_at_every_extreme() {
        for fs in [44100.0, 96000.0] {
            // Senoide forte, silêncio e um degrau no máximo da escala.
            let mut x = sine(110.0, 1.0, 0.4, fs);
            x.extend(vec![0.0; (0.2 * fs) as usize]);
            x.extend(vec![1.0; (0.2 * fs) as usize]);
            for knob in [0.0, 1.0] {
                for (dk, rk) in [
                    (DelayKind::Digital, ReverbKind::Spring),
                    (DelayKind::Analog, ReverbKind::Plate),
                    (DelayKind::Tape, ReverbKind::Hall),
                ] {
                    let s = Settings {
                        input: 4.0,
                        tropicalia_on: true,
                        tropicalia_fuzz: knob,
                        tropicalia_volume: 1.0,
                        mangue_on: true,
                        mangue_sustain: knob,
                        mangue_tone: knob,
                        mangue_volume: 1.0,
                        amp_gain: knob,
                        amp_bass: knob,
                        amp_mid: knob,
                        amp_treble: knob,
                        amp_master: 1.0,
                        calcadao_on: true,
                        calcadao_rate: 0.1 + 6.0 * knob,
                        calcadao_depth: knob,
                        calcadao_mix: knob,
                        repente_on: true,
                        repente_kind: dk,
                        repente_time: 0.02,
                        repente_feedback: 0.95 * knob,
                        repente_mix: knob,
                        catedral_on: true,
                        catedral_kind: rk,
                        catedral_decay: knob,
                        catedral_tone: knob,
                        catedral_mix: knob,
                        ..settings()
                    };
                    let peak = run(&s, &x, fs).iter().flatten().fold(0f64, |m, v| {
                        if v.is_finite() {
                            m.max(v.abs())
                        } else {
                            f64::NAN
                        }
                    });
                    assert!(peak < 20.0, "pico {peak} em fs={fs}, botões em {knob}");
                }
            }
        }
    }

    #[test]
    fn pedals_at_noon_stay_near_the_bypassed_level() {
        let fs = 48000.0;
        // Amp limpo, para o nível dos pedais aparecer na saída.
        let base = Settings {
            amp_gain: 0.25,
            ..settings()
        };
        let x = sine(220.0, 0.15, 0.6, fs);
        let half = x.len() / 2;
        let level = |s: Settings| rms_db(&run(&s, &x, fs)[half..]);
        let dry = level(base);
        let mut worst = 0f64;
        for (name, s) in [
            (
                "Tropicália",
                Settings {
                    tropicalia_on: true,
                    ..base
                },
            ),
            (
                "Manguebeat",
                Settings {
                    mangue_on: true,
                    ..base
                },
            ),
            (
                "Calçadão",
                Settings {
                    calcadao_on: true,
                    ..base
                },
            ),
            (
                "Repente",
                Settings {
                    repente_on: true,
                    ..base
                },
            ),
            (
                "Catedral",
                Settings {
                    catedral_on: true,
                    ..base
                },
            ),
        ] {
            let diff = level(s) - dry;
            println!("{name}: {diff:+.1} dB");
            worst = worst.max(diff.abs());
        }
        assert!(worst < 5.0, "algum pedal mudou o nível em {worst:.1} dB");
    }

    #[test]
    fn switched_off_effects_leave_the_signal_untouched() {
        let fs = 48000.0;
        let x = sine(330.0, 0.2, 0.3, fs);
        let a = run(&settings(), &x, fs);
        let b = run(
            &Settings {
                calcadao_mix: 1.0,
                repente_mix: 1.0,
                catedral_mix: 1.0,
                tropicalia_fuzz: 0.0,
                mangue_sustain: 0.0,
                ..settings()
            },
            &x,
            fs,
        );
        let diff = a
            .iter()
            .zip(&b)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .fold(0.0, f64::max);
        assert!(diff < 1e-6, "{diff}");
    }

    #[test]
    fn silence_stays_silent_when_pedals_switch() {
        let fs = 48000.0;
        let hot = Settings {
            tropicalia_fuzz: 0.9,
            mangue_sustain: 1.0,
            amp_gain: 1.0,
            ..settings()
        };
        for (tropicalia_on, mangue_on) in [(true, false), (false, true), (true, true)] {
            let on = Settings {
                tropicalia_on,
                mangue_on,
                ..hot
            };
            // O botão muda com o pedal desligado, que é quando a carga fica velha.
            let moved = Settings {
                tropicalia_fuzz: 0.2,
                ..hot
            };
            let mut e = Engine::new(fs, &on);
            let mut peak = 0f64;
            for s in [&on, &moved, &on] {
                for _ in 0..12000 {
                    peak = peak.max(e.process(0.0, s)[0].abs());
                }
            }
            let db = 20.0 * peak.log10();
            println!("fuzz {tropicalia_on} / muff {mangue_on}: estalo de {db:.0} dB");
            assert!(db < -60.0);
        }
    }
}
