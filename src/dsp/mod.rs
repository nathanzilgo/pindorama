//! Cadeia de sinal completa.
//!
//! A ordem é livre; a de fábrica é
//! entrada → TROPICÁLIA → MANGUEBEAT → TRIO ELÉTRICO → CALÇADÃO → REPENTE → PEDRA DO INGÁ

mod amp;
mod fuzz;
mod modulation;
mod reverb;
mod util;

use amp::{Amp, Cabinet};
use fuzz::{Manguebeat, Tropicalia};
use modulation::Calcadao;
pub use modulation::{DelayKind, Repente};
use reverb::Inga;
pub use reverb::ReverbKind;
use util::{Glide, Oversampler};

/// Cada peça da cadeia, na ordem de fábrica.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Block {
    Tropicalia,
    Mangue,
    Amp,
    Calcadao,
    Repente,
    Inga,
}

impl Block {
    pub const ALL: [Block; 6] = [
        Block::Tropicalia,
        Block::Mangue,
        Block::Amp,
        Block::Calcadao,
        Block::Repente,
        Block::Inga,
    ];
    /// Quantas ordens existem: 6!
    pub const ORDERS: usize = 720;

    fn circuit(self) -> bool {
        matches!(self, Block::Tropicalia | Block::Mangue | Block::Amp)
    }

    /// A ordem de número `index`; a 0 é a de fábrica.
    pub fn order(mut index: usize) -> [Block; 6] {
        let mut order = Self::ALL;
        let mut choices = Self::ORDERS;
        for i in 0..order.len() {
            choices /= order.len() - i;
            let pick = i + index / choices;
            index %= choices;
            order[i..=pick].rotate_right(1);
        }
        order
    }

    /// O número de uma ordem; o inverso de [`Block::order`].
    pub fn order_index(order: &[Block; 6]) -> usize {
        let mut choices = Self::ORDERS;
        let mut index = 0;
        for (i, block) in order.iter().enumerate() {
            choices /= order.len() - i;
            let smaller = |b: &&Block| (**b as usize) < *block as usize;
            index += choices * order[i + 1..].iter().filter(smaller).count();
        }
        index
    }
}

/// Posição de todos os controles. Os botões vão de 0 a 1, exceto onde indicado.
#[derive(Clone, Copy)]
pub struct Settings {
    pub order: [Block; 6],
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

    pub inga_on: bool,
    pub inga_kind: ReverbKind,
    pub inga_decay: f64,
    pub inga_tone: f64,
    pub inga_mix: f64,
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
            calcadao_depth calcadao_mix repente_feedback repente_mix inga_decay
            inga_tone inga_mix);
    }
}

/// Liga/desliga de cada bloco, sempre com fusão curta para não estalar.
struct Switches {
    tropicalia: Glide,
    mangue: Glide,
    cabinet: Glide,
    calcadao: Glide,
    repente: Glide,
    inga: Glide,
}

/// Quanto cada chave está ligada nesta amostra.
struct Levels {
    tropicalia: f64,
    mangue: f64,
    cabinet: f64,
    calcadao: f64,
    repente: f64,
    inga: f64,
}

pub struct Engine {
    order: [Block; 6],
    fade: Glide,
    settling: usize,
    settle_time: usize,
    /// Taxa sobreamostrada.
    high: f64,
    now: Settings,
    glide_k: f64,
    counter: usize,
    noise: u32,
    /// Um por grupo de circuitos vizinhos; efeitos entre eles separam no máximo três.
    oversamplers: [Oversampler; 3],
    tropicalia: Tropicalia,
    mangue: Manguebeat,
    amp: Amp,
    cabinet: Cabinet,
    calcadao: Calcadao,
    repente: Repente,
    inga: Inga,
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
            order: settings.order,
            fade: Glide::new(1.0, 0.003, fs),
            settling: 0,
            settle_time: (0.03 * fs) as usize,
            high,
            now: *settings,
            glide_k: 1.0 - (-(CONTROL_PERIOD as f64) / (0.015 * fs)).exp(),
            counter: 0,
            noise: 1,
            oversamplers: std::array::from_fn(|_| Oversampler::new()),
            tropicalia: Tropicalia::new(high, settings.tropicalia_fuzz),
            mangue: Manguebeat::new(high),
            amp: Amp::new(high),
            cabinet: Cabinet::new(fs),
            calcadao: Calcadao::new(fs),
            repente: Repente::new(fs),
            inga: Inga::new(fs),
            switches: Switches {
                tropicalia: switch(settings.tropicalia_on),
                mangue: switch(settings.mangue_on),
                cabinet: switch(settings.cabinet_on),
                calcadao: switch(settings.calcadao_on),
                repente: switch(settings.repente_on),
                inga: switch(settings.inga_on),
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
        self.inga.set(s.inga_kind, s.inga_tone);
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
        let on = Levels {
            tropicalia: sw.tropicalia.next(s.tropicalia_on as u8 as f64),
            mangue: sw.mangue.next(s.mangue_on as u8 as f64),
            cabinet: sw.cabinet.next(s.cabinet_on as u8 as f64),
            calcadao: sw.calcadao.next(s.calcadao_on as u8 as f64),
            repente: sw.repente.next(s.repente_on as u8 as f64),
            inga: sw.inga.next(s.inga_on as u8 as f64),
        };

        let mut y = [x; 2];
        let (order, mut at, mut group) = (self.order, 0, 0);
        while at < order.len() {
            match order[at] {
                Block::Calcadao => {
                    let (rate, depth) = (s.calcadao_rate, s.calcadao_depth);
                    y = self
                        .calcadao
                        .process(y, rate, depth, s.calcadao_mix * on.calcadao);
                }
                // Delay e reverb: a chave corta só o envio, então as caudas terminam sozinhas.
                Block::Repente => {
                    let echo = self.repente.process(
                        y.map(|v| v * on.repente),
                        s.repente_time,
                        s.repente_feedback,
                        s.repente_duel,
                    );
                    y = blend(y, echo, s.repente_mix, on.repente);
                }
                Block::Inga => {
                    let tail = self.inga.process(y.map(|v| v * on.inga), s.inga_decay);
                    y = blend(y, tail, s.inga_mix, on.inga);
                }
                // Circuitos vizinhos dividem uma passada de sobreamostragem. O amp fecha o
                // grupo, porque a caixa vem logo depois dele.
                Block::Tropicalia | Block::Mangue | Block::Amp => {
                    let start = at;
                    while order[at] != Block::Amp && order.get(at + 1).is_some_and(|b| b.circuit())
                    {
                        at += 1;
                    }
                    y = self.circuits(y, &order[start..=at], group, &on);
                    group += 1;
                }
            }
            at += 1;
        }
        let gain = s.output * self.reorder_gain(target.order);
        y.map(|v| v * gain)
    }

    /// Fuzz, Muff e amp são mono, como os de verdade. Desligado, o pedal deixa o estéreo passar.
    fn circuits(&mut self, y: [f64; 2], blocks: &[Block], group: usize, on: &Levels) -> [f64; 2] {
        let has = |b| blocks.contains(&b) as u8 as f64;
        let wet = has(Block::Amp)
            .max(has(Block::Tropicalia) * on.tropicalia)
            .max(has(Block::Mangue) * on.mangue);
        if wet <= OFF {
            return y;
        }
        let s = self.now;
        let (tropicalia, mangue, amp) = (&mut self.tropicalia, &mut self.mangue, &mut self.amp);
        let mono = 0.5 * (y[0] + y[1]);
        let mut out = self.oversamplers[group].process(mono, |mut v| {
            for block in blocks {
                match block {
                    Block::Tropicalia if on.tropicalia > OFF => {
                        let wet = tropicalia.process(v, s.tropicalia_fuzz);
                        v += on.tropicalia * (0.15 * s.tropicalia_volume.powi(2) * wet - v);
                    }
                    Block::Mangue if on.mangue > OFF => {
                        let wet = mangue.process(v, s.mangue_sustain, s.mangue_tone);
                        v += on.mangue * (3.2 * s.mangue_volume.powi(2) * wet - v);
                    }
                    Block::Amp => v = amp.process(v, s.amp_gain, s.amp_master),
                    _ => {}
                }
            }
            v
        });
        if blocks.contains(&Block::Amp) {
            out = 0.5 * (out + on.cabinet * (self.cabinet.process(out) - out));
        }
        y.map(|v| v + wet * (out - v))
    }

    /// Volume em volta de uma troca de ordem: some, troca, espera os circuitos assentarem e volta.
    fn reorder_gain(&mut self, wanted: [Block; 6]) -> f64 {
        if wanted != self.order && self.fade.value < 1e-3 {
            self.order = wanted;
            self.settling = self.settle_time;
        }
        let muted = wanted != self.order || self.settling > 0;
        self.settling = self.settling.saturating_sub(1);
        self.fade.next(!muted as u8 as f64)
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
            order: Block::ALL,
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
            inga_on: false,
            inga_kind: ReverbKind::Plate,
            inga_decay: 0.4,
            inga_tone: 0.6,
            inga_mix: 0.25,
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
                        inga_on: true,
                        inga_kind: rk,
                        inga_decay: knob,
                        inga_tone: knob,
                        inga_mix: knob,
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
                "Pedra do Ingá",
                Settings {
                    inga_on: true,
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
                inga_mix: 1.0,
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

    #[test]
    fn every_order_has_its_own_number() {
        assert_eq!(Block::order(0), Block::ALL);
        for i in 0..Block::ORDERS {
            assert_eq!(Block::order_index(&Block::order(i)), i);
        }
    }

    #[test]
    fn every_order_is_bounded_and_changes_without_a_pop() {
        let fs = 48000.0;
        let loud = Settings {
            tropicalia_on: true,
            mangue_on: true,
            calcadao_on: true,
            repente_on: true,
            inga_on: true,
            ..settings()
        };
        let order = |s: Settings, i| Settings {
            order: Block::order(i),
            ..s
        };
        let x = sine(110.0, 0.3, 0.12, fs);
        let mut e = Engine::new(fs, &loud);
        let mut peak = 0f64;
        for i in (0..Block::ORDERS).step_by(17) {
            for &v in &x {
                let [l, r] = e.process(v, &order(loud, i));
                assert!(l.is_finite() && r.is_finite());
                peak = peak.max(l.abs()).max(r.abs());
            }
            assert_eq!(e.order, Block::order(i));
        }
        println!("pico com tudo ligado: {peak:.2}");
        assert!(peak < 20.0);

        // Sem eco nem reverb, o que sobra em silêncio é o estalo da troca.
        let dry = Settings {
            repente_on: false,
            inga_on: false,
            ..loud
        };
        let mut e = Engine::new(fs, &dry);
        let mut pop = 0f64;
        for i in (0..Block::ORDERS).step_by(17) {
            for _ in 0..x.len() {
                pop = pop.max(e.process(0.0, &order(dry, i))[0].abs());
            }
        }
        println!("estalo: {:.0} dB", 20.0 * pop.log10());
        assert!(pop < 1e-3);
    }

    #[test]
    fn order_decides_what_the_amp_hears() {
        let fs = 48000.0;
        let x = sine(220.0, 0.2, 0.8, fs);
        let base = Settings {
            repente_on: true,
            repente_duel: true,
            repente_mix: 0.5,
            ..settings()
        };
        let width = |order| {
            let y = run(&Settings { order, ..base }, &x, fs);
            let side = |v: &[f64; 2]| (v[0] - v[1]).abs();
            y[y.len() / 2..].iter().map(side).fold(0.0, f64::max)
        };
        use Block::*;
        // Depois do amp o desafio é estéreo; antes dele tudo vira mono, até com um pedal
        // desligado no fim.
        assert!(width(Block::ALL) > 0.01);
        assert!(width([Repente, Tropicalia, Mangue, Amp, Calcadao, Inga]) < 1e-9);
        // Pedal desligado depois do eco não estraga o estéreo.
        assert!(width([Amp, Repente, Tropicalia, Mangue, Calcadao, Inga]) > 0.01);
    }
}
