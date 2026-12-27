//! Os dois fuzzes. Rodam na taxa sobreamostrada; entrada e saída em volts.

use super::util::OnePole;

const VT: f64 = 0.02585;

/// TROPICÁLIA: o circuito do Fuzz Face de germânio (dois transistores com realimentação),
/// resolvido por análise nodal com Newton a cada amostra.
///
/// Incógnitas: base de Q1, coletor de Q1 (= base de Q2), emissor de Q2, coletor de Q2.
pub struct Tropicalia {
    dt: f64,
    /// Tensões das junções: Vbe1, Vbc1, Vbe2, Vbc2.
    vj: [f64; 4],
    v_in_cap: f64,
    v_wiper: f64,
    v_miller: [f64; 2],
    dc: f64,
    out_hp: OnePole,
}

impl Tropicalia {
    const VCC: f64 = 9.0;
    const R_SOURCE: f64 = 10e3; // impedância do captador + pedal em série
    const C_IN: f64 = 2.2e-6;
    const R_FEEDBACK: f64 = 100e3;
    const R_C1: f64 = 33e3;
    const R_C2: f64 = 8.53e3; // 8k2 + 330R
    const R_FUZZ: f64 = 1e3;
    const C_FUZZ: f64 = 20e-6;
    const C_MILLER: f64 = 100e-12;
    const IS: f64 = 5e-7;
    const BETA: [f64; 2] = [80.0, 120.0];
    const BETA_R: f64 = 10.0;

    /// Começa em repouso, com os capacitores já carregados para esta posição do botão.
    pub fn new(fs: f64, fuzz: f64) -> Self {
        let mut s = Self {
            dt: 1.0 / fs,
            vj: [0.15, -0.4, 0.15, -4.0],
            v_in_cap: 0.0,
            v_wiper: 0.0,
            v_miller: [0.0; 2],
            dc: 0.0,
            out_hp: OnePole::new(32.0, fs),
        };
        // Ponto de operação: com dt "infinito" os capacitores viram circuito aberto.
        s.dt = 1e9;
        s.dc = s.solve(0.0, fuzz);
        s.dt = 1.0 / fs;
        s
    }

    fn solve(&mut self, vin: f64, fuzz: f64) -> f64 {
        let g_in = 1.0 / (Self::R_SOURCE + self.dt / Self::C_IN);
        let gf = 1.0 / Self::R_FEEDBACK;
        let (g1, g2) = (1.0 / Self::R_C1, 1.0 / Self::R_C2);
        let gm = Self::C_MILLER / self.dt;

        // Potenciômetro de fuzz: ra acima do cursor, rb abaixo (com o capacitor em paralelo).
        let ra = (1.0 - fuzz) * Self::R_FUZZ + 1.0;
        let rb = fuzz * Self::R_FUZZ + 1.0;
        let gw = 1.0 / rb + Self::C_FUZZ / self.dt;
        let iw = Self::C_FUZZ / self.dt * self.v_wiper;
        let ge = gw / (1.0 + ra * gw);
        let ie = iw / (1.0 + ra * gw);

        let mut v = [0.0; 4];
        for _ in 0..30 {
            // Ebers-Moll linearizado em torno de vj.
            let junction = |v: f64| {
                let e = Self::IS * (v / VT).exp();
                let g = e / VT;
                (g, e - Self::IS - g * v)
            };
            let [(gf1, if1), (gr1, ir1), (gf2, if2), (gr2, ir2)] = self.vj.map(junction);
            let kr = 1.0 + 1.0 / Self::BETA_R;
            let [b1, b2] = Self::BETA;

            // ic = f - kr*r, ib = f/beta + r/beta_r; colunas: B, C, E, K.
            let ic1 = [gf1 - kr * gr1, kr * gr1, 0.0, 0.0];
            let ib1 = [gf1 / b1 + gr1 / Self::BETA_R, -gr1 / Self::BETA_R, 0.0, 0.0];
            let ic2 = [0.0, gf2 - kr * gr2, -gf2, kr * gr2];
            let ib2 = [
                0.0,
                gf2 / b2 + gr2 / Self::BETA_R,
                -gf2 / b2,
                -gr2 / Self::BETA_R,
            ];
            let (jc1, jb1) = (if1 - kr * ir1, if1 / b1 + ir1 / Self::BETA_R);
            let (jc2, jb2) = (if2 - kr * ir2, if2 / b2 + ir2 / Self::BETA_R);
            let [m1, m2] = self.v_miller;

            let mut a = [
                [g_in + gf + gm, -gm, -gf, 0.0, 0.0],
                [-gm, g1 + 2.0 * gm, 0.0, -gm, 0.0],
                [-gf, 0.0, ge + gf, 0.0, 0.0],
                [0.0, -gm, 0.0, g2 + gm, 0.0],
            ];
            for c in 0..4 {
                a[0][c] += ib1[c];
                a[1][c] += ic1[c] + ib2[c];
                a[2][c] -= ic2[c] + ib2[c];
                a[3][c] += ic2[c];
            }
            a[0][4] = (vin - self.v_in_cap) * g_in - jb1 - gm * m1;
            a[1][4] = Self::VCC * g1 - jc1 - jb2 + gm * (m1 - m2);
            a[2][4] = ie + jc2 + jb2;
            a[3][4] = Self::VCC * g2 - jc2 + gm * m2;
            v = gauss(a);

            let target = [v[0], v[0] - v[1], v[1] - v[2], v[1] - v[3]];
            let mut error = 0f64;
            for (vj, t) in self.vj.iter_mut().zip(target) {
                error = error.max((t - *vj).abs());
                // Limita o passo na região exponencial, como o SPICE.
                *vj = if t > 0.1 && t - *vj > 2.0 * VT {
                    if *vj > 0.0 {
                        *vj + VT * ((t - *vj) / VT).ln_1p()
                    } else {
                        0.1
                    }
                } else {
                    t
                };
            }
            if error < 1e-6 {
                break;
            }
        }

        self.v_in_cap += self.dt / Self::C_IN * (vin - v[0] - self.v_in_cap) * g_in;
        self.v_wiper = (v[2] + ra * iw) / (1.0 + ra * gw);
        self.v_miller = [v[1] - v[0], v[3] - v[1]];
        v[3]
    }

    pub fn process(&mut self, x: f64, fuzz: f64) -> f64 {
        let y = self.solve(x, fuzz) - self.dc;
        self.out_hp.hp(y)
    }
}

/// Eliminação de Gauss com pivotamento parcial em um sistema 4x4 aumentado.
fn gauss(mut a: [[f64; 5]; 4]) -> [f64; 4] {
    for i in 0..4 {
        let p = (i..4)
            .max_by(|&r, &s| a[r][i].abs().total_cmp(&a[s][i].abs()))
            .unwrap();
        a.swap(i, p);
        for r in i + 1..4 {
            let k = a[r][i] / a[i][i];
            for c in i..5 {
                a[r][c] -= k * a[i][c];
            }
        }
    }
    let mut v = [0.0; 4];
    for i in (0..4).rev() {
        let sum: f64 = (i + 1..4).map(|c| a[i][c] * v[c]).sum();
        v[i] = (a[i][4] - sum) / a[i][i];
    }
    v
}

/// Estágio de ganho do Big Muff com um par de diodos na realimentação:
/// `Cf dv/dt = i - v/Rf - 2 Is sinh(v / nVt)`, resolvido com Euler implícito.
struct DiodeStage {
    coupling: OnePole,
    c_dt: f64,
    v: f64,
}

impl DiodeStage {
    const R_IN: f64 = 8.2e3;
    const R_F: f64 = 470e3;
    const C_F: f64 = 470e-12;
    const IS: f64 = 2.52e-9;
    const NVT: f64 = 1.752 * VT;

    fn new(fs: f64) -> Self {
        Self {
            coupling: OnePole::new(194.0, fs), // 0,1 uF com 8k2
            c_dt: Self::C_F * fs,
            v: 0.0,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let i = -self.coupling.hp(x) / Self::R_IN + self.c_dt * self.v;
        let g = self.c_dt + 1.0 / Self::R_F;
        // Os dois limites superiores de |v|: só a parte linear ou só os diodos.
        let bound = (i.abs() / g).min(Self::NVT * (i.abs() / (2.0 * Self::IS)).asinh());
        let mut v = bound.copysign(i);
        for _ in 0..5 {
            let e = (v / Self::NVT).exp();
            let (sinh, cosh) = (0.5 * (e - 1.0 / e), 0.5 * (e + 1.0 / e));
            let f = g * v + 2.0 * Self::IS * sinh - i;
            let d = g + 2.0 * Self::IS * cosh / Self::NVT;
            v -= f / d;
        }
        self.v = v;
        v
    }
}

/// MANGUEBEAT: Big Muff. Booster, dois estágios com diodos e o controle de tom passivo
/// que cava os médios.
pub struct Manguebeat {
    input_hp: OnePole,
    input_lp: OnePole,
    clip: [DiodeStage; 2],
    tone_lp: OnePole,
    tone_hp: OnePole,
    out_hp: OnePole,
}

impl Manguebeat {
    pub fn new(fs: f64) -> Self {
        Self {
            input_hp: OnePole::new(40.0, fs),
            input_lp: OnePole::new(1800.0, fs),
            clip: [DiodeStage::new(fs), DiodeStage::new(fs)],
            tone_lp: OnePole::new(408.0, fs),  // 39k com 10 nF
            tone_hp: OnePole::new(1809.0, fs), // 22k com 4 nF
            out_hp: OnePole::new(30.0, fs),
        }
    }

    pub fn process(&mut self, x: f64, sustain: f64, tone: f64) -> f64 {
        let boosted = 12.0 * self.input_lp.lp(self.input_hp.hp(x));
        let driven = 4.0 * (boosted / 4.0).tanh() * (0.01 + 0.99 * sustain * sustain);
        // 0,65: o transistor sozinho não tem ganho de malha aberta infinito.
        let a = self.clip[0].process(driven * 0.65);
        let b = self.clip[1].process(a * 0.65);
        let shaped = (1.0 - tone) * self.tone_lp.lp(b) + tone * self.tone_hp.hp(b);
        self.out_hp.hp(shaped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::testing::{level_at, sine};

    const FS: f64 = 192000.0;

    #[test]
    fn fuzz_face_biases_like_the_real_circuit() {
        // Num Fuzz Face de germânio saudável o coletor de Q2 fica por volta de 4,5 V.
        let dc = Tropicalia::new(FS, 0.5).dc;
        assert!((3.5..6.0).contains(&dc), "coletor de Q2 em {dc} V");
    }

    #[test]
    fn fuzz_face_cleans_up_with_less_input() {
        let thd = |amp: f64| {
            let mut f = Tropicalia::new(FS, 0.8);
            let y: Vec<f64> = sine(220.0, amp, 0.6, FS)
                .iter()
                .map(|&x| f.process(x, 0.8))
                .collect();
            let tail = &y[y.len() / 2..];
            level_at(tail, 660.0, FS).max(level_at(tail, 440.0, FS)) - level_at(tail, 220.0, FS)
        };
        assert!(thd(0.2) > -15.0, "{}", thd(0.2));
        assert!(thd(0.0003) < thd(0.2) - 10.0, "{}", thd(0.0003));
    }

    #[test]
    fn big_muff_sustains_and_scoops_mids() {
        // Sustain: 20 dB a menos na entrada quase não muda a saída.
        let out = |amp: f64, freq: f64, tone: f64| {
            let mut f = Manguebeat::new(FS);
            let y: Vec<f64> = sine(freq, amp, 0.3, FS)
                .iter()
                .map(|&x| f.process(x, 0.9, tone))
                .collect();
            level_at(&y[y.len() / 2..], freq, FS)
        };
        assert!(out(0.2, 300.0, 0.5) - out(0.02, 300.0, 0.5) < 4.0);
        assert!(out(0.2, 850.0, 0.5) < out(0.2, 120.0, 0.5) - 3.0);
        assert!(out(0.2, 850.0, 0.5) < out(0.2, 5000.0, 0.5) + 1.0);
    }
}
