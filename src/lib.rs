//! PINDORAMA: amp e pedais de guitarra com sotaque brasileiro.

mod audio;
mod dsp;
mod editor;

pub use audio::run_standalone;

use atomic_float::AtomicF32;
use dsp::{Block, DelayKind, Ear, Engine, Feeder, Repente, ReverbKind, Settings};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditor;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Figura rítmica do delay quando ele segue o andamento da música.
#[derive(Clone, Copy, PartialEq, Enum)]
pub enum Sync {
    #[id = "free"]
    #[name = "LIVRE"]
    Free,
    #[id = "quarter"]
    #[name = "1/4"]
    Quarter,
    #[id = "dotted-eighth"]
    #[name = "1/8."]
    DottedEighth,
    #[id = "eighth"]
    #[name = "1/8"]
    Eighth,
    #[id = "eighth-triplet"]
    #[name = "1/8T"]
    EighthTriplet,
}

impl Sync {
    fn beats(self) -> Option<f64> {
        match self {
            Sync::Free => None,
            Sync::Quarter => Some(1.0),
            Sync::DottedEighth => Some(0.75),
            Sync::Eighth => Some(0.5),
            Sync::EighthTriplet => Some(1.0 / 3.0),
        }
    }
}

#[derive(Params)]
pub struct PindoramaParams {
    /// Número da ordem das peças; ver [`Block::order`].
    #[id = "order"]
    order: IntParam,
    /// Afinador pequeno no letreiro do amp. Não mexe no som.
    #[id = "live_tuner"]
    live_tuner: BoolParam,

    #[id = "input"]
    input: FloatParam,
    #[id = "output"]
    output: FloatParam,

    #[id = "trop_on"]
    tropicalia_on: BoolParam,
    #[id = "trop_fuzz"]
    tropicalia_fuzz: FloatParam,
    #[id = "trop_vol"]
    tropicalia_volume: FloatParam,

    #[id = "mangue_on"]
    mangue_on: BoolParam,
    #[id = "mangue_sus"]
    mangue_sustain: FloatParam,
    #[id = "mangue_tone"]
    mangue_tone: FloatParam,
    #[id = "mangue_vol"]
    mangue_volume: FloatParam,

    #[id = "amp_gain"]
    amp_gain: FloatParam,
    #[id = "amp_bass"]
    amp_bass: FloatParam,
    #[id = "amp_mid"]
    amp_mid: FloatParam,
    #[id = "amp_treble"]
    amp_treble: FloatParam,
    #[id = "amp_master"]
    amp_master: FloatParam,
    #[id = "cab_on"]
    cabinet_on: BoolParam,

    // Os ids "calc_" e "cat_" vêm de nomes antigos e ficam, para não perder ajustes já salvos.
    #[id = "calc_on"]
    bonfim_on: BoolParam,
    #[id = "calc_rate"]
    bonfim_rate: FloatParam,
    #[id = "calc_depth"]
    bonfim_depth: FloatParam,
    #[id = "calc_mix"]
    bonfim_mix: FloatParam,

    #[id = "rep_on"]
    repente_on: BoolParam,
    #[id = "rep_kind"]
    repente_kind: EnumParam<DelayKind>,
    #[id = "rep_time"]
    repente_time: FloatParam,
    #[id = "rep_sync"]
    repente_sync: EnumParam<Sync>,
    #[id = "rep_fb"]
    repente_feedback: FloatParam,
    #[id = "rep_mix"]
    repente_mix: FloatParam,
    #[id = "rep_duel"]
    repente_duel: BoolParam,

    #[id = "cat_on"]
    inga_on: BoolParam,
    #[id = "cat_kind"]
    inga_kind: EnumParam<ReverbKind>,
    #[id = "cat_decay"]
    inga_decay: FloatParam,
    #[id = "cat_tone"]
    inga_tone: FloatParam,
    #[id = "cat_mix"]
    inga_mix: FloatParam,
}

/// Botão comum, mostrado de 0 a 10 como num amp de verdade.
fn knob(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_value_to_string(Arc::new(|v| format!("{:.1}", v * 10.0)))
        .with_string_to_value(Arc::new(|s| Some(s.trim().parse::<f32>().ok()? / 10.0)))
}

fn trim(name: &str) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::gain_range(-20.0, 20.0))
        .with_unit(" dB")
        .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
        .with_string_to_value(formatters::s2v_f32_gain_to_db())
}

fn skewed(name: &str, default: f32, min: f32, max: f32, unit: &'static str) -> FloatParam {
    let factor = FloatRange::skew_factor(-1.2);
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor }).with_unit(unit)
}

impl Default for PindoramaParams {
    fn default() -> Self {
        let last = Block::ORDERS as i32 - 1;
        Self {
            // Cada troca corta o som por um instante, então não serve para automação.
            order: IntParam::new("Ordem", 0, IntRange::Linear { min: 0, max: last })
                .non_automatable()
                .hide_in_generic_ui(),
            live_tuner: BoolParam::new("Afinador ao vivo", false)
                .non_automatable()
                .hide_in_generic_ui(),

            input: trim("Entrada"),
            output: trim("Saída"),

            tropicalia_on: BoolParam::new("Tropicália", false),
            tropicalia_fuzz: knob("Tropicália: Fuzz", 0.7),
            tropicalia_volume: knob("Tropicália: Volume", 0.5),

            mangue_on: BoolParam::new("Manguebeat", false),
            mangue_sustain: knob("Manguebeat: Sustain", 0.6),
            mangue_tone: knob("Manguebeat: Tom", 0.5),
            mangue_volume: knob("Manguebeat: Volume", 0.5),

            amp_gain: knob("Trio Elétrico: Ganho", 0.5),
            amp_bass: knob("Trio Elétrico: Grave", 0.5),
            amp_mid: knob("Trio Elétrico: Médio", 0.6),
            amp_treble: knob("Trio Elétrico: Agudo", 0.5),
            amp_master: knob("Trio Elétrico: Master", 0.5),
            cabinet_on: BoolParam::new("Trio Elétrico: Caixa", true),

            bonfim_on: BoolParam::new("Bonfim", false),
            bonfim_rate: skewed("Bonfim: Velocidade", 0.6, 0.1, 6.0, " Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            bonfim_depth: knob("Bonfim: Profundidade", 0.5),
            bonfim_mix: knob("Bonfim: Mix", 0.6),

            repente_on: BoolParam::new("Repente", false),
            repente_kind: EnumParam::new("Repente: Tipo", DelayKind::Digital),
            repente_time: skewed("Repente: Tempo", 380.0, 20.0, 1500.0, " ms")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            repente_sync: EnumParam::new("Repente: Sincronia", Sync::Free),
            repente_feedback: knob("Repente: Repetições", 0.35),
            repente_mix: knob("Repente: Mix", 0.3),
            repente_duel: BoolParam::new("Repente: Desafio", false),

            inga_on: BoolParam::new("Pedra do Ingá", false),
            inga_kind: EnumParam::new("Pedra do Ingá: Tipo", ReverbKind::Plate),
            inga_decay: knob("Pedra do Ingá: Decaimento", 0.4),
            inga_tone: knob("Pedra do Ingá: Tom", 0.6),
            inga_mix: knob("Pedra do Ingá: Mix", 0.25),
        }
    }
}

impl PindoramaParams {
    fn settings(&self, tempo: f64) -> Settings {
        let repente_time = match self.repente_sync.value().beats() {
            Some(beats) => (beats * 60.0 / tempo).min(Repente::MAX_SECONDS),
            None => self.repente_time.value() as f64 / 1000.0,
        };
        Settings {
            order: Block::order(self.order.value() as usize),
            input: self.input.value() as f64,
            output: self.output.value() as f64,
            tropicalia_on: self.tropicalia_on.value(),
            tropicalia_fuzz: self.tropicalia_fuzz.value() as f64,
            tropicalia_volume: self.tropicalia_volume.value() as f64,
            mangue_on: self.mangue_on.value(),
            mangue_sustain: self.mangue_sustain.value() as f64,
            mangue_tone: self.mangue_tone.value() as f64,
            mangue_volume: self.mangue_volume.value() as f64,
            amp_gain: self.amp_gain.value() as f64,
            amp_bass: self.amp_bass.value() as f64,
            amp_mid: self.amp_mid.value() as f64,
            amp_treble: self.amp_treble.value() as f64,
            amp_master: self.amp_master.value() as f64,
            cabinet_on: self.cabinet_on.value(),
            bonfim_on: self.bonfim_on.value(),
            bonfim_rate: self.bonfim_rate.value() as f64,
            bonfim_depth: self.bonfim_depth.value() as f64,
            bonfim_mix: self.bonfim_mix.value() as f64,
            repente_on: self.repente_on.value(),
            repente_kind: self.repente_kind.value(),
            repente_time,
            // No máximo as repetições quase não caem, mas nunca crescem.
            repente_feedback: self.repente_feedback.value() as f64 * 0.95,
            repente_mix: self.repente_mix.value() as f64,
            repente_duel: self.repente_duel.value(),
            inga_on: self.inga_on.value(),
            inga_kind: self.inga_kind.value(),
            inga_decay: self.inga_decay.value() as f64,
            inga_tone: self.inga_tone.value() as f64,
            inga_mix: self.inga_mix.value() as f64,
        }
    }
}

/// O que um medidor da interface mostra.
#[derive(Default)]
pub struct Meter {
    /// Pico recente, que cai aos poucos.
    level: AtomicF32,
    /// Maior pico desde a última leitura da interface, para nenhum clipping passar batido.
    peak: AtomicF32,
}

impl Meter {
    fn feed(&self, peak: f32, decay: f32) {
        let held = self.level.load(Ordering::Relaxed) * decay;
        self.level.store(held.max(peak), Ordering::Relaxed);
        self.peak.fetch_max(peak, Ordering::Relaxed);
    }
}

/// O que o áudio e a interface contam um ao outro.
#[derive(Default)]
pub struct Meters {
    /// O que chega da placa, antes do botão ENTRADA.
    input: Meter,
    output: Meter,
    ear: Ear,
    /// Afinador aberto: a saída fica muda.
    tuning: AtomicBool,
}

pub struct Pindorama {
    params: Arc<PindoramaParams>,
    engine: Option<(Engine, Feeder)>,
    sample_rate: f32,
    /// Canais da entrada que levam a guitarra.
    guitar: Range<usize>,
    meters: Arc<Meters>,
}

impl Default for Pindorama {
    fn default() -> Self {
        let params: Arc<PindoramaParams> = Arc::default();
        // Numa DAW quem guarda os botões é o projeto.
        if audio::session().is_some() {
            audio::restore_knobs(&params);
        }
        Self {
            params,
            engine: None,
            sample_rate: 48000.0,
            guitar: 0..2,
            meters: Arc::default(),
        }
    }
}

/// O canal escolhido no app avulso, ou todos. Numa entrada mono não há o que escolher.
fn guitar_channels(inputs: usize, chosen: Option<usize>) -> Range<usize> {
    match chosen {
        Some(channel) if channel < inputs && inputs > 1 => channel..channel + 1,
        _ => 0..inputs,
    }
}

fn average(frame: impl Iterator<Item = f32>, channels: &Range<usize>) -> f64 {
    let picked = frame.skip(channels.start).take(channels.len());
    picked.map(f64::from).sum::<f64>() / channels.len() as f64
}

const fn layout(inputs: u32, outputs: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(inputs),
        main_output_channels: NonZeroU32::new(outputs),
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for Pindorama {
    const NAME: &'static str = "Pindorama";
    const VENDOR: &'static str = "Pindorama";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[layout(2, 2), layout(1, 2), layout(1, 1)];
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type Editor = EguiEditor<editor::PindoramaEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.params.clone(), self.meters.clone())
    }

    fn activate(
        &mut self,
        layout: &AudioIOLayout,
        config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = config.sample_rate;
        let inputs = layout.main_input_channels.map_or(1, |n| n.get() as usize);
        self.guitar = guitar_channels(inputs, audio::session().and_then(|s| s.choice.channel));
        let settings = self.params.settings(120.0);
        let fs = config.sample_rate as f64;
        self.engine = Some((
            Engine::new(fs, &settings),
            Feeder::new(fs, &self.meters.ear),
        ));
        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some((engine, feeder)) = &mut self.engine else {
            return ProcessStatus::Error("processamento antes da ativação");
        };
        let tempo = context.transport().tempo.unwrap_or(120.0).max(1.0);
        let mut settings = self.params.settings(tempo);
        if self.meters.tuning.load(Ordering::Relaxed) {
            settings.output = 0.0;
        }

        let (mut peak_in, mut peak) = (0f32, 0f32);
        for mut frame in buffer.iter_samples() {
            // Em mono para estéreo o segundo canal chega zerado e não entra na média.
            let guitar = frame.iter_mut().skip(self.guitar.start);
            peak_in = guitar
                .take(self.guitar.len())
                .fold(peak_in, |m, s| m.max(s.abs()));
            let input = average(frame.iter_mut().map(|s| *s), &self.guitar);
            feeder.push(input, &self.meters.ear);
            let [left, right] = engine.process(input, &settings);
            if frame.len() == 1 {
                *frame.get_mut(0).unwrap() = (0.5 * (left + right)) as f32;
            } else {
                *frame.get_mut(0).unwrap() = left as f32;
                *frame.get_mut(1).unwrap() = right as f32;
            }
            peak = peak.max(left.abs().max(right.abs()) as f32);
        }

        let decay = (-(buffer.samples() as f32) / (0.25 * self.sample_rate)).exp();
        self.meters.input.feed(peak_in, decay);
        self.meters.output.feed(peak, decay);
        ProcessStatus::KeepAlive
    }
}

impl Vst3Plugin for Pindorama {
    const VST3_CLASS_ID: [u8; 16] = *b"PindoramaGuitar1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_vst3!(Pindorama);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_chosen_channel_reaches_the_pedals() {
        let (mic, guitar) = (0.75, 0.25);
        let heard = |chosen| average([mic, guitar].into_iter(), &guitar_channels(2, chosen));
        assert_eq!(heard(Some(1)), 0.25);
        assert_eq!(heard(Some(0)), 0.75);
        assert_eq!(heard(None), 0.5);
        // Entrada mono: o segundo canal do buffer chega zerado.
        let mono = average([0.25, 0.0].into_iter(), &guitar_channels(1, Some(1)));
        assert_eq!(mono, 0.25);
    }
}
