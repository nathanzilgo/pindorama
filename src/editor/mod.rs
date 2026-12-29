//! Interface: o trio elétrico em cima, os cinco pedais embaixo e, no rodapé, a história de
//! cada um.

mod canvas;
mod tuner;

use crate::audio::{self, Choice, Session};
use crate::dsp::Block;
use crate::{Meter, Meters, PindoramaParams};
use canvas::{Canvas, HEIGHT, KnobStyle, TITLE_FONT, WIDTH, hex};
use egui::{Align2, Color32, FontData, FontDefinitions, FontFamily, vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::LogicalSize;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{
    EguiEditor, EguiEditorState, EguiNiceSettings, Frame, NiceEguiApp, RepaintNotifier, baseview,
    create_egui_editor,
};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tuner::Tuner;

const MIN_SIZE: LogicalSize<f32> = LogicalSize::new(WIDTH * 0.6, HEIGHT * 0.6);

const CREAM: Color32 = hex(0xF6E9CC);
const INK: Color32 = hex(0x1A1512);
const YELLOW: Color32 = hex(0xFFC928);
const PEDAL_W: f32 = 206.0;
const PEDAL_H: f32 = 330.0;
const PEDAL_Y: f32 = 322.0;
const CHAIN_X: f32 = 212.0;
const CHAIN_STEP: f32 = 84.0;

/// Fundo de escala, com folga para o arredondamento da placa.
const CLIP: f32 = 0.999;
const CLIP_HOLD: Duration = Duration::from_millis(1500);

const STORY_HOME: &str = "PINDORAMA, “terra das palmeiras” em tupi, é um dos nomes desta terra \
    antes de Brasil. Passe o mouse sobre cada peça para conhecer a história dela.";
const STORY_AMP: &str = "TRIO ELÉTRICO · No carnaval de 1950, em Salvador, Dodô e Osmar ligaram \
    seus paus elétricos num Ford 1929 com alto-falantes. A rua virou palco.";
const STORY_CHAIN: &str = "ORDEM · Arraste uma peça para mudar o caminho do som. Clique duplo \
    volta à ordem de fábrica. Fuzz e amp são mono: juntam os lados do que vier antes.";
const STORIES: [&str; 5] = [
    "TROPICÁLIA · Em 1968 o fuzz dos Mutantes, com pedais feitos em casa por Cláudio César Dias \
     Baptista, misturou guitarra e baião e escandalizou os festivais.",
    "MANGUEBEAT · Recife, anos 90: uma antena parabólica enfiada na lama. Chico Science & Nação \
     Zumbi somaram maracatu e guitarra pesada: caranguejos com cérebro.",
    "BONFIM · A fitinha do Senhor do Bonfim, em Salvador, leva três nós, e cada nó é um pedido. \
     Este chorus tem três vozes, e as fitas balançam na velocidade dele.",
    "REPENTE · Dois violeiros improvisam e um responde ao outro. Ligue o DESAFIO e as repetições \
     se alternam entre os lados. A arte vem da xilogravura de cordel.",
    "PEDRA DO INGÁ · Na Paraíba, um paredão à beira do riacho Bacamarte guarda gravuras que ninguém \
     decifrou. Itacoatiara, em tupi, é pedra riscada. Aqui, a pedra devolve o eco.",
];

pub struct PindoramaEditor {
    params: Arc<PindoramaParams>,
    meters: Arc<Meters>,
    /// Último clipping visto na entrada e na saída.
    clipped: [Option<Instant>; 2],
    context: Option<GuiContext>,
    /// Fase do balanço das fitas do Bonfim.
    wave: f32,
    /// Só existe no app avulso.
    session: Option<Session>,
    menu: Option<AudioMenu>,
    tuner: Tuner,
    /// Botões já gravados em disco.
    saved_knobs: String,
}

/// Menu de áudio aberto: o que está ligado e o que foi marcado.
struct AudioMenu {
    inputs: Vec<String>,
    outputs: Vec<String>,
    choice: Choice,
    buffer: Option<(u32, u32)>,
    error: Option<String>,
}

impl AudioMenu {
    fn open(session: &Session) -> Self {
        let (inputs, outputs) = audio::devices();
        Self {
            inputs,
            outputs,
            choice: session.choice.clone(),
            buffer: session.buffer,
            error: session.error.clone(),
        }
    }
}

pub fn create(
    params: Arc<PindoramaParams>,
    meters: Arc<Meters>,
) -> Option<EguiEditor<PindoramaEditor>> {
    let mut hint = ResizeHint::resizable()
        .with_min_logical_size(MIN_SIZE)
        .with_aspect_ratio(WIDTH as u32, HEIGHT as u32);
    hint.preserve_aspect_ratio = true;
    let session = audio::session();
    let menu = session
        .as_ref()
        .filter(|s| s.first_run || s.error.is_some())
        .map(AudioMenu::open);
    create_egui_editor(
        EguiEditorState::from_size(LogicalSize::new(WIDTH, HEIGHT), 1.0),
        RepaintNotifier::new(),
        EguiNiceSettings::new()
            .with_tile("Pindorama")
            .with_resize_hint(hint),
        PindoramaEditor {
            params,
            meters,
            clipped: [None; 2],
            context: None,
            wave: 0.0,
            session,
            menu,
            tuner: Tuner::default(),
            saved_knobs: String::new(),
        },
    )
}

impl PindoramaEditor {
    /// Só no app avulso. Sem permissão de escrita os botões apenas não são lembrados.
    fn save_knobs(&mut self) {
        if self.session.is_none() {
            return;
        }
        let knobs = audio::describe_knobs(&self.params);
        if knobs != self.saved_knobs {
            let _ = audio::save_knobs(&knobs);
            self.saved_knobs = knobs;
        }
    }
}

/// Usa a Impact do Windows nos títulos; sem ela, fica a fonte padrão do egui.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\impact.ttf") {
        let data = Arc::new(FontData::from_owned(bytes));
        fonts.font_data.insert("impact".into(), data);
        family.insert(0, "impact".into());
    }
    fonts
        .families
        .insert(FontFamily::Name(TITLE_FONT.into()), family);
    fonts
}

impl NiceEguiApp for PindoramaEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), baseview::HandlerError> {
        egui_ctx.set_fonts(fonts());
        // Picos de quando a janela estava fechada não contam.
        for meter in [&self.meters.input, &self.meters.output] {
            meter.peak.store(0.0, Ordering::Relaxed);
        }
        self.context = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.save_knobs();
        // Fechar a janela não pode deixar a guitarra muda.
        self.meters.tuning.store(false, Ordering::Relaxed);
        self.context = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let Some(context) = self.context.clone() else {
            return;
        };
        let p = self.params.clone();
        if p.bonfim_on.value() {
            let dt = ui.input(|i| i.stable_dt).min(0.1);
            self.wave = (self.wave + dt * p.bonfim_rate.value()).fract();
        }
        // Compara a cada quadro, mas só grava quando ninguém está arrastando um botão.
        if !ui.input(|i| i.pointer.any_down()) {
            self.save_knobs();
        }
        let meters = self.meters.clone();
        let level = meters.output.level.load(Ordering::Relaxed);
        for (clipped, meter) in self.clipped.iter_mut().zip([&meters.input, &meters.output]) {
            if meter.peak.swap(0.0, Ordering::Relaxed) >= CLIP {
                *clipped = Some(Instant::now());
            }
        }

        ResizableWindow::new("janela")
            .min_size(vec2(MIN_SIZE.width, MIN_SIZE.height))
            .show(ui, |ui| {
                let mut c = Canvas::new(ui, context.param_setter());
                background(&c);
                if let Some(menu) = &mut self.menu {
                    if audio_menu(&c, menu) {
                        self.menu = None;
                    }
                    return;
                }
                header(&c, &p);
                let recent = |t: Option<Instant>| t.is_some_and(|t| t.elapsed() < CLIP_HOLD);
                meter(&c, 868.0, &meters.input, recent(self.clipped[0]));
                meter(&c, 1014.0, &meters.output, recent(self.clipped[1]));
                let order = chain(&c, &p);
                if let Some(session) = &self.session
                    && c.chip(
                        [722.0, 28.0, 92.0, 18.0],
                        "configurações",
                        "CONFIGURAÇÕES",
                        false,
                        YELLOW,
                        hex(0x0F2F28),
                    )
                {
                    self.menu = Some(AudioMenu::open(session));
                }
                let mut open = meters.tuning.load(Ordering::Relaxed);
                let area = [722.0, 6.0, 92.0, 18.0];
                if c.chip(area, "afinador", "AFINADOR", open, YELLOW, hex(0x0F2F28)) {
                    open = !open;
                    meters.tuning.store(open, Ordering::Relaxed);
                }
                if open || p.live_tuner.value() {
                    self.tuner.listen(&meters.ear);
                }
                amp(&c, &p, level, &self.tuner);
                let x = |i: usize| 17.0 + i as f32 * (PEDAL_W + 14.0);
                // Os pedais aparecem na ordem em que o som passa por eles.
                let pedals: Vec<Block> = order.into_iter().filter(|b| *b != Block::Amp).collect();
                if open {
                    self.tuner.draw(&c);
                }
                let shown = if open { 0 } else { pedals.len() };
                for (i, pedal) in pedals.iter().take(shown).enumerate() {
                    match pedal {
                        Block::Tropicalia => tropicalia(&mut c, &p, x(i)),
                        Block::Mangue => manguebeat(&c, &p, x(i)),
                        Block::Bonfim => bonfim(&mut c, &p, x(i), self.wave),
                        Block::Repente => repente(&c, &p, x(i)),
                        Block::Inga => inga(&c, &p, x(i)),
                        Block::Amp => {}
                    }
                }

                let story = if c.hovering([16.0, 52.0, 1088.0, 256.0]) {
                    STORY_AMP
                } else if c.hovering([CHAIN_X, 10.0, 6.0 * CHAIN_STEP, 32.0]) {
                    STORY_CHAIN
                } else if open {
                    tuner::STORY
                } else {
                    (0..5)
                        .find(|&i| c.hovering([x(i), PEDAL_Y, PEDAL_W, PEDAL_H]))
                        .map_or(STORY_HOME, |i| match pedals[i] {
                            Block::Tropicalia => STORIES[0],
                            Block::Mangue => STORIES[1],
                            Block::Bonfim => STORIES[2],
                            Block::Repente => STORIES[3],
                            Block::Inga => STORIES[4],
                            Block::Amp => STORY_AMP,
                        })
                };
                c.rect([0.0, 664.0, WIDTH, 36.0], 0.0, hex(0x0B1F1A));
                c.label(
                    WIDTH / 2.0,
                    682.0,
                    12.5,
                    Align2::CENTER_CENTER,
                    story,
                    CREAM,
                );
            });
        // Mantém lâmpadas, fitas e automação do host em movimento.
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

/// Painel de azulejos no espírito de Athos Bulcão: um quarto de círculo por peça, girado
/// sem regra aparente.
fn background(c: &Canvas) {
    c.rect([-2000.0, -2000.0, 5000.0, 5000.0], 0.0, hex(0x0F2F28));
    const T: f32 = 40.0;
    for row in 0..18 {
        for col in 0..28 {
            let turn = (row * 7 + col * 5 + (row * col) % 3) % 4;
            let (x, y) = (col as f32 * T, row as f32 * T);
            let (cx, cy) = [(x, y), (x + T, y), (x + T, y + T), (x, y + T)][turn];
            let mut wedge = vec![[cx, cy]];
            wedge.extend((0..=8).map(|i| {
                let a = (turn as f32 + i as f32 / 8.0) * PI / 2.0;
                [cx + a.cos() * T * 0.8, cy + a.sin() * T * 0.8]
            }));
            c.convex(&wedge, hex(0x143A31));
        }
    }
}

/// Desenha o menu e devolve `true` quando ele deve fechar.
fn audio_menu(c: &Canvas, menu: &mut AudioMenu) -> bool {
    let (panel, muted) = (hex(0x0B1F1A), CREAM.gamma_multiply(0.75));
    c.rect([120.0, 60.0, 880.0, 580.0], 16.0, panel);
    c.frame([120.0, 60.0, 880.0, 580.0], 16.0, 2.0, YELLOW);
    let center = Align2::CENTER_CENTER;
    c.title(560.0, 100.0, 34.0, center, "CONFIGURAÇÕES DE ÁUDIO", YELLOW);

    let asio = menu.choice.asio().is_some();
    let columns = [
        (
            150.0,
            "ENTRADA (GUITARRA)",
            "Nenhuma",
            &menu.inputs,
            &mut menu.choice.input,
        ),
        (
            570.0,
            "SAÍDA (FONES OU CAIXAS)",
            "Padrão do Windows",
            &menu.outputs,
            &mut menu.choice.output,
        ),
    ];
    for (x, title, none, devices, chosen) in columns {
        c.label(x, 146.0, 14.0, Align2::LEFT_CENTER, title, CREAM);
        if asio && x > 500.0 {
            let text = "Com ASIO, o som sai pela mesma placa da entrada.";
            c.label(x, 181.0, 13.0, Align2::LEFT_CENTER, text, muted);
            continue;
        }
        // Com muitos dispositivos as linhas encolhem para caber.
        let step = (270.0 / (devices.len() + 1) as f32).min(40.0);
        let options = std::iter::once(None).chain(devices.iter().map(Some));
        for (i, device) in options.enumerate() {
            let area = [x, 164.0 + i as f32 * step, 400.0, step - 6.0];
            let name = device.map_or(none, |d| d.as_str());
            let on = chosen.as_ref() == device;
            if c.chip(area, &format!("{title}{i}"), name, on, YELLOW, panel) {
                *chosen = device.cloned();
            }
        }
    }

    if menu.choice.input.is_some() {
        let title = "CANAL DA GUITARRA (ENTRADA ESTÉREO)";
        c.label(150.0, 450.0, 14.0, Align2::LEFT_CENTER, title, CREAM);
        let options = [
            ("Canal 1", Some(0)),
            ("Canal 2", Some(1)),
            ("Os dois", None),
        ];
        for (i, (name, channel)) in options.into_iter().enumerate() {
            let area = [150.0 + i as f32 * 136.0, 466.0, 128.0, 34.0];
            let on = menu.choice.channel == channel;
            if c.chip(area, name, name, on, YELLOW, panel) {
                menu.choice.channel = channel;
            }
        }
        c.label(570.0, 450.0, 14.0, Align2::LEFT_CENTER, "LATÊNCIA", CREAM);
        if asio {
            let title = "BUFFER (AMOSTRAS)";
            c.label(570.0, 380.0, 14.0, Align2::LEFT_CENTER, title, CREAM);
            for (i, frames) in audio::BUFFERS.into_iter().enumerate() {
                let area = [570.0 + i as f32 * 67.5, 396.0, 62.5, 34.0];
                let on = menu.choice.buffer == frames;
                let id = format!("buffer {frames}");
                if c.chip(area, &id, &frames.to_string(), on, YELLOW, panel) {
                    menu.choice.buffer = frames;
                }
            }
        } else if let Some((frames, rate)) = menu.buffer {
            let ms = frames * 1000 / rate;
            let text = format!("Buffer: {frames} amostras ({ms} ms), fixado pelo Windows");
            c.label(970.0, 450.0, 12.0, Align2::RIGHT_CENTER, &text, muted);
        }
        // Fora do ASIO o bloco já tem 10 ms, e menos que isso só picotaria.
        let latencies = audio::LATENCIES_MS
            .into_iter()
            .filter(|&ms| asio || ms >= 10);
        for (i, ms) in latencies.enumerate() {
            let area = [570.0 + i as f32 * 57.5, 466.0, 53.0, 34.0];
            let (name, on) = (format!("{ms} ms"), menu.choice.latency_ms == ms);
            if c.chip(area, &name, &name, on, YELLOW, panel) {
                menu.choice.latency_ms = ms;
            }
        }
    }

    let (text, color) = match &menu.error {
        Some(error) => (error.as_str(), hex(0xFF7A66)),
        None => (
            "Prefira fones: um microfone na entrada com as caixas abertas dá microfonia.",
            muted,
        ),
    };
    c.label(560.0, 526.0, 13.5, center, text, color);
    let note = "Ao salvar, o app fecha e abre de novo.";
    c.label(560.0, 550.0, 12.0, center, note, muted);

    let buttons = [("VOLTAR", 330.0, false), ("SALVAR E REABRIR", 570.0, true)];
    let [back, save] =
        buttons.map(|(text, x, on)| c.chip([x, 580.0, 220.0, 38.0], text, text, on, YELLOW, panel));
    if save && let Err(e) = audio::save_and_restart(&menu.choice) {
        menu.error = Some(format!("Não consegui salvar a escolha: {e}"));
    }
    back
}

fn header(c: &Canvas, p: &PindoramaParams) {
    // Palmeira.
    let green = hex(0x3FB26B);
    c.line(
        &[[33.0, 44.0], [35.0, 30.0], [34.0, 17.0]],
        3.0,
        hex(0xB98A4E),
    );
    for a in [-2.9f32, -2.3, -0.85, -0.25, 0.35, 2.75] {
        let tip = |k: f32| {
            [
                34.0 + a.cos() * 15.0 * k,
                17.0 + a.sin() * 11.0 * k + 5.0 * k * k,
            ]
        };
        c.line(&[tip(0.0), tip(0.35), tip(0.7), tip(1.0)], 3.0, green);
    }
    c.title(60.0, 26.0, 30.0, Align2::LEFT_CENTER, "PINDORAMA", YELLOW);

    let style = KnobStyle {
        body: hex(0x1F4A3F),
        rim: hex(0x0A1B17),
        pointer: YELLOW,
        label: CREAM,
    };
    c.knob(&p.input, [842.0, 19.0], 12.0, "ENTRADA", style);
    c.knob(&p.output, [988.0, 19.0], 12.0, "SAÍDA", style);
}

/// Barra de -48 dB a 0 dB com o valor embaixo. No clipping, tudo vira aviso.
fn meter(c: &Canvas, x: f32, meter: &Meter, clipped: bool) {
    let db = util::gain_to_db(meter.level.load(Ordering::Relaxed));
    let red = hex(0xFF4B3A);
    const BARS: usize = 20;
    c.rect([x, 10.0, BARS as f32 * 4.0 + 3.0, 15.0], 3.0, hex(0x0A1B17));
    for i in 0..BARS {
        let from = i as f32 * 2.4 - 48.0;
        let color = match from {
            _ if clipped || from >= -3.0 => red,
            -12.0.. => YELLOW,
            _ => hex(0x35C46A),
        };
        let lit = clipped || db > from;
        let color = if lit {
            color
        } else {
            color.lerp_to_gamma(INK, 0.75)
        };
        c.rect([x + 2.0 + i as f32 * 4.0, 12.0, 3.0, 11.0], 0.5, color);
    }
    let (text, color) = if clipped {
        ("CLIPPING".to_string(), red)
    } else if db > -60.0 {
        (format!("{db:.0} dB"), CREAM)
    } else {
        ("sem sinal".to_string(), CREAM.gamma_multiply(0.6))
    };
    c.label(x + 41.5, 36.0, 10.5, Align2::CENTER_CENTER, &text, color);
}

/// Faixa com a ordem das peças. Devolve a ordem a desenhar, que durante o arraste já é a nova.
fn chain(c: &Canvas, p: &PindoramaParams) -> [Block; 6] {
    let set = |index: usize| {
        c.setter.begin_set_parameter(&p.order);
        c.setter.set_parameter(&p.order, index as i32);
        c.setter.end_set_parameter(&p.order);
    };
    let mut order = Block::order(p.order.value() as usize);
    let look = |block| match block {
        Block::Tropicalia => ("TROPICÁLIA", hex(0xF2437A), p.tropicalia_on.value()),
        Block::Mangue => ("MANGUEBEAT", hex(0xB6E32B), p.mangue_on.value()),
        Block::Amp => ("AMP", hex(0xEF6A1A), true),
        Block::Bonfim => ("BONFIM", hex(0x5DB4EE), p.bonfim_on.value()),
        Block::Repente => ("REPENTE", hex(0xE9D8A6), p.repente_on.value()),
        Block::Inga => ("INGÁ", hex(0xE0404A), p.inga_on.value()),
    };
    let slot = |i: usize| CHAIN_X + i as f32 * CHAIN_STEP;
    const W: f32 = CHAIN_STEP - 10.0;

    let mut held = None;
    for (i, block) in order.into_iter().enumerate() {
        let id = format!("ordem {block:?}");
        let response = c.interact(
            c.area(slot(i), 14.0, W, 24.0),
            &id,
            egui::Sense::click_and_drag(),
        );
        if response.double_clicked() {
            set(0);
        }
        if (response.dragged() || response.drag_stopped())
            && let Some([x, _]) = c.pointer()
        {
            held = Some((i, block, x, response.drag_stopped()));
        }
    }
    if let Some((from, _, x, dropped)) = held {
        let to = (((x - CHAIN_X) / CHAIN_STEP).max(0.0) as usize).min(5);
        if from < to {
            order[from..=to].rotate_left(1);
        } else {
            order[to..=from].rotate_right(1);
        }
        if dropped && from != to {
            set(Block::order_index(&order));
        }
    }

    let draw = |block, x: f32| {
        let (name, color, on) = look(block);
        let paper = hex(0x0F2F28);
        let area = [x, 14.0, W, 24.0];
        c.rect(area, 5.0, if on { color } else { paper });
        c.frame(area, 5.0, 1.2, color);
        let ink = if on { INK } else { color };
        c.label(x + W / 2.0, 26.0, 10.0, Align2::CENTER_CENTER, name, ink);
    };
    for (i, block) in order.into_iter().enumerate() {
        if i > 0 {
            let x = slot(i) - 7.5;
            c.convex(&[[x, 22.5], [x + 5.0, 26.0], [x, 29.5]], CREAM);
        }
        if held.is_none_or(|(_, b, ..)| b != block) {
            draw(block, slot(i));
        }
    }
    if let Some((_, block, x, _)) = held {
        draw(block, (x - W / 2.0).clamp(slot(0), slot(5)));
    }
    order
}

fn amp(c: &Canvas, p: &PindoramaParams, level: f32, tuner: &Tuner) {
    let orange = hex(0xEF6A1A);
    c.rect(
        [19.0, 57.0, 1088.0, 254.0],
        16.0,
        Color32::from_black_alpha(110),
    );
    c.rect([16.0, 52.0, 1088.0, 254.0], 16.0, hex(0xB9470C));
    c.rect([20.0, 55.0, 1080.0, 246.0], 14.0, orange);

    // Cordão de lâmpadas: é o medidor de saída, de -48 dB a 0 dB.
    let lit = (util::gain_to_db(level) + 48.0) / 48.0;
    const BULBS: usize = 30;
    let colors = [YELLOW, hex(0x35C46A), hex(0x2FA8E0), hex(0xF2437A)];
    let wire: Vec<_> = (0..=120)
        .map(|i| {
            let t = i as f32 / 120.0;
            let sag = (t * BULBS as f32 * PI).sin().abs() * 3.0;
            [36.0 + t * 1048.0, 66.0 + sag]
        })
        .collect();
    c.line(&wire, 1.5, INK);
    for i in 0..BULBS {
        let t = (i as f32 + 0.5) / BULBS as f32;
        let (x, color) = (36.0 + t * 1048.0, colors[i % 4]);
        if t < lit {
            c.circle(x, 74.0, 9.0, color.gamma_multiply(0.35));
            c.circle(x, 74.0, 5.0, color);
            c.circle(x - 1.3, 72.6, 1.7, Color32::WHITE);
        } else {
            c.circle(x, 74.0, 5.0, color.lerp_to_gamma(INK, 0.6));
        }
    }

    // Cornetas e alto-falantes dos dois lados do caminhão.
    for side in [0.0, 878.0] {
        c.rect([34.0 + side, 90.0, 174.0, 196.0], 8.0, hex(0x2A1D16));
        for (x, y, r) in [
            (78.0, 139.0, 38.0),
            (164.0, 139.0, 38.0),
            (78.0, 232.0, 38.0),
            (164.0, 232.0, 38.0),
        ] {
            let x = x + side;
            c.circle(x, y, r, hex(0x0F0B09));
            c.ring(x, y, r - 2.0, 3.0, hex(0xC9B187));
            c.circle(x, y, r * 0.78, hex(0x3A2A21));
            for k in [0.68, 0.54, 0.4] {
                c.ring(x, y, r * k, 1.0, hex(0x5A4334));
            }
            c.circle(x, y, r * 0.27, hex(0xC9B187));
            c.circle(x - 2.0, y - 2.5, r * 0.16, hex(0xEBDDBE));
        }
    }

    let board = [222.0, 90.0, 676.0, 92.0];
    if p.live_tuner.value() {
        tuner.draw_small(c, board);
    } else {
        sign(c, board);
    }
    let area = [712.0, 157.0, 108.0, 18.0];
    let (text, paper) = ("AFINADOR AO VIVO", hex(0x2A1D16));
    c.toggle_chip(&p.live_tuner, area, text, YELLOW, paper);

    // Painel de controles.
    c.rect([222.0, 192.0, 676.0, 94.0], 8.0, hex(0x2A1D16));
    c.frame([225.0, 195.0, 670.0, 88.0], 6.0, 1.2, hex(0xC9B187));
    let style = KnobStyle {
        body: CREAM,
        rim: hex(0x0F0B09),
        pointer: hex(0xC43E08),
        label: CREAM,
    };
    let knobs = [
        (&p.amp_gain, "GANHO"),
        (&p.amp_bass, "GRAVE"),
        (&p.amp_mid, "MÉDIO"),
        (&p.amp_treble, "AGUDO"),
        (&p.amp_master, "MASTER"),
    ];
    for (i, (param, label)) in knobs.into_iter().enumerate() {
        c.knob(param, [284.0 + i as f32 * 104.0, 232.0], 23.0, label, style);
    }
    c.label(
        824.0,
        214.0,
        10.5,
        Align2::CENTER_CENTER,
        "CAIXA 4x12",
        CREAM,
    );
    let text = if p.cabinet_on.value() {
        "LIGADA"
    } else {
        "DESLIGADA"
    };
    c.toggle_chip(
        &p.cabinet_on,
        [784.0, 226.0, 80.0, 24.0],
        text,
        YELLOW,
        hex(0x2A1D16),
    );
}

/// Letreiro, com raios como os da carroceria pintada.
fn sign(c: &Canvas, board: [f32; 4]) {
    c.rect(board, 8.0, CREAM);
    for (i, color) in [hex(0xF2437A), YELLOW, hex(0x2FA8E0)].iter().enumerate() {
        let d = i as f32 * 13.0;
        c.convex(
            &[
                [236.0 + d, 96.0],
                [246.0 + d, 96.0],
                [270.0 + d, 176.0],
                [260.0 + d, 176.0],
            ],
            *color,
        );
        c.convex(
            &[
                [884.0 - d, 96.0],
                [874.0 - d, 96.0],
                [850.0 - d, 176.0],
                [860.0 - d, 176.0],
            ],
            *color,
        );
    }
    c.title(
        562.5,
        129.5,
        56.0,
        Align2::CENTER_CENTER,
        "TRIO ELÉTRICO",
        hex(0xF2B48A),
    );
    c.title(
        560.0,
        127.0,
        56.0,
        Align2::CENTER_CENTER,
        "TRIO ELÉTRICO",
        hex(0xC43E08),
    );
    let sub = "Salvador, 1950 · válvulas, médios e rua cheia";
    c.label(560.0, 168.0, 12.0, Align2::CENTER_CENTER, sub, INK);
}

fn pedal_box(c: &Canvas, x: f32, body: Color32, edge: Color32) {
    c.rect(
        [x + 3.0, PEDAL_Y + 5.0, PEDAL_W, PEDAL_H],
        14.0,
        Color32::from_black_alpha(110),
    );
    c.rect([x, PEDAL_Y, PEDAL_W, PEDAL_H], 14.0, edge);
    c.rect(
        [x + 3.0, PEDAL_Y + 3.0, PEDAL_W - 6.0, PEDAL_H - 6.0],
        12.0,
        body,
    );
}

/// Redondo como o Fuzz Face, com o sol psicodélico das capas de 1968.
fn tropicalia(c: &mut Canvas, p: &PindoramaParams, x: f32) {
    let (cx, cy, r) = (x + PEDAL_W / 2.0, PEDAL_Y + 103.0, 103.0);
    c.circle(cx + 3.0, cy + 5.0, r, Color32::from_black_alpha(110));
    c.circle(cx, cy, r, hex(0x5B1A63));
    let colors = [hex(0xF2437A), YELLOW, hex(0x1FA35C), hex(0x2FA8E0)];
    const RAYS: usize = 24;
    for i in 0..RAYS {
        // Raios curvos, em fatias retas curtas.
        let edge = |k: f32, side: f32| {
            let a = (i as f32 + side) / RAYS as f32 * TAU + 0.55 * k;
            let d = k * (r - 5.0);
            [cx + a.cos() * d, cy + a.sin() * d]
        };
        let ks = (0..=10).map(|k| k as f32 / 10.0);
        let a: Vec<_> = ks.clone().map(|k| edge(k, 0.0)).collect();
        let b: Vec<_> = ks.map(|k| edge(k, 1.0)).collect();
        c.ribbon(&a, &b, colors[i % 4]);
    }
    c.ring(cx, cy, r - 4.0, 3.0, hex(0x5B1A63));

    let style = KnobStyle {
        body: hex(0x5B1A63),
        rim: INK,
        pointer: YELLOW,
        label: CREAM,
    };
    for (param, dx, label) in [
        (&p.tropicalia_fuzz, -43.0, "FUZZ"),
        (&p.tropicalia_volume, 43.0, "VOLUME"),
    ] {
        c.circle(cx + dx, cy - 22.0, 36.0, hex(0x5B1A63));
        c.rect([cx + dx - 27.0, cy + 6.0, 54.0, 17.0], 8.0, hex(0x5B1A63));
        c.knob(param, [cx + dx, cy - 22.0], 23.0, label, style);
    }
    c.circle(cx, cy + 55.0, 25.0, hex(0x5B1A63));
    c.footswitch(
        &p.tropicalia_on,
        [cx, cy + 55.0],
        [cx, cy - 74.0],
        hex(0xFF4B3A),
    );

    // Folha de bananeira com o nome.
    let (leaf, ly) = (hex(0x1FA35C), PEDAL_Y + 268.0);
    let outline = |sign: f32| -> Vec<[f32; 2]> {
        (0..=24)
            .map(|i| {
                let t = i as f32 / 24.0;
                let bulge = (t * PI).sin().max(0.0).powf(0.6) * 46.0;
                [x + 2.0 + t * (PEDAL_W - 4.0), ly + sign * bulge]
            })
            .collect()
    };
    c.ribbon(&outline(-1.0), &outline(1.0), leaf);
    for i in 1..12 {
        let t = i as f32 / 12.0;
        let (vx, h) = (x + t * PEDAL_W, (t * PI).sin().max(0.0).powf(0.6) * 40.0);
        for sign in [-1.0, 1.0] {
            c.line(
                &[[vx - 10.0, ly], [vx + 4.0, ly + sign * h]],
                1.2,
                hex(0x178048),
            );
        }
    }
    c.line(&[[x + 2.0, ly], [x + PEDAL_W, ly]], 2.5, hex(0x9BD770));
    c.title(
        cx + 1.5,
        ly - 6.5,
        34.0,
        Align2::CENTER_CENTER,
        "TROPICÁLIA",
        hex(0x0C4A2A),
    );
    c.title(
        cx,
        ly - 8.0,
        34.0,
        Align2::CENTER_CENTER,
        "TROPICÁLIA",
        YELLOW,
    );
    c.label(
        cx,
        ly + 22.0,
        11.5,
        Align2::CENTER_CENTER,
        "fuzz de germânio",
        CREAM,
    );
}

fn manguebeat(c: &Canvas, p: &PindoramaParams, x: f32) {
    let (mud, neon) = (hex(0x3B2F26), hex(0xB6E33A));
    pedal_box(c, x, mud, hex(0x1D1712));
    let cx = x + PEDAL_W / 2.0;
    let style = KnobStyle {
        body: hex(0x1D1712),
        rim: hex(0x0E0B09),
        pointer: neon,
        label: CREAM,
    };
    for (param, dx, label) in [
        (&p.mangue_volume, -64.0, "VOLUME"),
        (&p.mangue_tone, 0.0, "TOM"),
        (&p.mangue_sustain, 64.0, "SUSTAIN"),
    ] {
        c.knob(param, [cx + dx, PEDAL_Y + 38.0], 21.0, label, style);
    }

    // Raízes de mangue.
    let ground = PEDAL_Y + 212.0;
    for i in -4..=4 {
        let (top, foot) = (i as f32 * 7.0, i as f32 * 23.0);
        let root: Vec<_> = (0..=10)
            .map(|k| {
                let t = k as f32 / 10.0;
                let spread = top + (foot - top) * t.sqrt();
                [cx + spread, ground - 68.0 + 78.0 * t]
            })
            .collect();
        c.line(&root, 2.2, hex(0x5A4636));
    }

    // Caranguejo.
    let (red, dark) = (hex(0xE8502A), hex(0x8E2A12));
    let y = PEDAL_Y + 172.0;
    for side in [-1.0f32, 1.0] {
        for (i, dy) in [2.0, 9.0, 16.0].into_iter().enumerate() {
            let reach = 62.0 - i as f32 * 6.0;
            let knee = [cx + side * (reach - 16.0), y + dy - 8.0];
            let foot = [cx + side * reach, y + dy + 14.0];
            c.line(&[[cx + side * 26.0, y + dy], knee, foot], 4.0, red);
        }
        let claw = [cx + side * 60.0, y - 31.0];
        c.line(
            &[
                [cx + side * 28.0, y - 8.0],
                [cx + side * 53.0, y - 13.0],
                claw,
            ],
            5.5,
            red,
        );
        c.ellipse(claw[0], claw[1] - 6.0, 13.0, 15.0, red);
        let notch = [
            [claw[0] - side * 1.0, claw[1] - 7.0],
            [claw[0] - side * 9.0, claw[1] - 24.0],
            [claw[0] + side * 3.0, claw[1] - 24.0],
        ];
        c.convex(&notch, mud);
        c.line(
            &[[cx + side * 9.0, y - 16.0], [cx + side * 11.0, y - 28.0]],
            2.5,
            red,
        );
        c.circle(cx + side * 11.0, y - 30.0, 4.5, CREAM);
        c.circle(cx + side * 11.0, y - 30.0, 2.0, INK);
    }
    c.ellipse(cx, y + 2.0, 36.0, 22.0, dark);
    c.ellipse(cx, y, 36.0, 21.0, red);
    c.line(
        &[[cx - 10.0, y + 9.0], [cx, y + 12.0], [cx + 10.0, y + 9.0]],
        2.0,
        dark,
    );

    // Antena parabólica cravada no casco.
    c.line(&[[cx, y - 14.0], [cx, y - 38.0]], 2.5, CREAM);
    let dish: Vec<_> = (0..=12)
        .map(|i| {
            let a = PI * (0.05 + 0.9 * i as f32 / 12.0);
            [cx + a.cos() * 17.0, y - 50.0 + a.sin() * 13.0]
        })
        .collect();
    c.convex(&dish, CREAM);
    c.line(&[[cx, y - 40.0], [cx, y - 56.0]], 2.0, neon);
    c.circle(cx, y - 57.0, 2.8, neon);

    c.title(
        cx,
        PEDAL_Y + 234.0,
        33.0,
        Align2::CENTER_CENTER,
        "MANGUEBEAT",
        neon,
    );
    c.label(
        cx,
        PEDAL_Y + 259.0,
        11.5,
        Align2::CENTER_CENTER,
        "fuzz grande, sustain sem fim",
        CREAM,
    );
    c.footswitch(
        &p.mangue_on,
        [cx, PEDAL_Y + 295.0],
        [cx + 56.0, PEDAL_Y + 295.0],
        neon,
    );
}

/// Fitinhas amarradas no gradil da igreja, balançando na velocidade do chorus.
fn bonfim(c: &mut Canvas, p: &PindoramaParams, x: f32, phase: f32) {
    let (white, blue) = (hex(0xF7F4EA), hex(0x164A94));
    pedal_box(c, x, white, blue);
    let cx = x + PEDAL_W / 2.0;

    let (top, h) = (PEDAL_Y + 84.0, 126.0);
    c.clipped([x + 3.0, top, PEDAL_W - 6.0, h], |c| {
        c.rect([x, top, PEDAL_W, h], 0.0, hex(0xBFE2F2));
        let iron = hex(0x2B3A55);
        for i in 0..10 {
            c.rect([x + 11.0 + i as f32 * 20.0, top, 3.0, h], 0.0, iron);
        }
        for y in [top + 8.0, top + h - 14.0] {
            c.rect([x, y, PEDAL_W, 4.0], 0.0, iron);
        }
        let colors = [
            hex(0xE5322D),
            YELLOW,
            hex(0x1F9E54),
            hex(0xF2437A),
            hex(0x2477D4),
            hex(0xF58220),
            hex(0xFFFFFF),
            hex(0x7B3FA6),
            hex(0x2FC1C9),
        ];
        for (i, color) in colors.into_iter().enumerate() {
            let knot = x + 22.5 + i as f32 * 20.0;
            let length = 98.0 + (i * 5 % 4) as f32 * 5.0;
            // Presa no nó, a fita balança mais na ponta e vira de lado conforme o vento.
            let edge = |side: f32| -> Vec<[f32; 2]> {
                (0..=24)
                    .map(|k| {
                        let t = k as f32 / 24.0;
                        let a = phase * TAU + i as f32 * 0.55 - t * 3.2;
                        let half = 5.6 + 1.6 * (a + 1.0).cos();
                        [
                            knot + 11.0 * t * a.sin() + side * half,
                            top + 10.0 + t * length,
                        ]
                    })
                    .collect()
            };
            let (left, right) = (edge(-1.0), edge(1.0));
            c.ribbon(&left, &right, color);
            // A frase impressa, que de longe vira um risco.
            let ink = if i == 1 || i == 6 { blue } else { white };
            for k in (4..22).step_by(3) {
                let mid = |k: usize| [(left[k][0] + right[k][0]) / 2.0, left[k][1]];
                c.line(&[mid(k), mid(k + 1)], 1.6, ink);
            }
            c.ellipse(knot, top + 10.0, 7.5, 5.0, color);
            c.line(
                &[[knot - 4.0, top + 12.5], [knot + 4.0, top + 7.5]],
                1.2,
                iron,
            );
        }
    });

    let style = KnobStyle {
        body: blue,
        rim: hex(0x0B2A58),
        pointer: YELLOW,
        label: blue,
    };
    for (param, dx, label) in [
        (&p.bonfim_rate, -64.0, "VELOC."),
        (&p.bonfim_depth, 0.0, "PROFUND."),
        (&p.bonfim_mix, 64.0, "MIX"),
    ] {
        c.knob(param, [cx + dx, PEDAL_Y + 38.0], 21.0, label, style);
    }
    let center = Align2::CENTER_CENTER;
    c.title(cx, PEDAL_Y + 234.0, 36.0, center, "BONFIM", blue);
    let sub = "chorus de três nós e três pedidos";
    c.label(cx, PEDAL_Y + 259.0, 11.5, center, sub, blue);
    c.footswitch(
        &p.bonfim_on,
        [cx, PEDAL_Y + 295.0],
        [cx + 56.0, PEDAL_Y + 295.0],
        hex(0xE5322D),
    );
}

fn repente(c: &Canvas, p: &PindoramaParams, x: f32) {
    let (paper, red) = (hex(0xEBD9AE), hex(0xB3261E));
    pedal_box(c, x, paper, INK);
    c.frame(
        [x + 7.0, PEDAL_Y + 7.0, PEDAL_W - 14.0, PEDAL_H - 14.0],
        8.0,
        1.6,
        INK,
    );
    let cx = x + PEDAL_W / 2.0;
    let style = KnobStyle {
        body: INK,
        rim: hex(0x4A3B2C),
        pointer: paper,
        label: INK,
    };
    for (param, dx, label) in [
        (&p.repente_time, -61.0, "TEMPO"),
        (&p.repente_feedback, 0.0, "REPETIÇÕES"),
        (&p.repente_mix, 61.0, "MIX"),
    ] {
        c.knob(param, [cx + dx, PEDAL_Y + 40.0], 20.0, label, style);
    }

    // Xilogravura: sol, mandacarus e duas violas frente a frente.
    let base = PEDAL_Y + 172.0;
    let sun = [cx, PEDAL_Y + 115.0];
    for i in 0..16 {
        let a = i as f32 / 16.0 * TAU;
        let at = |da: f32, d: f32| [sun[0] + (a + da).cos() * d, sun[1] + (a + da).sin() * d];
        c.convex(&[at(-0.13, 13.0), at(0.0, 23.0), at(0.13, 13.0)], red);
    }
    c.circle(sun[0], sun[1], 11.0, red);
    c.line(&[[x + 14.0, base], [x + PEDAL_W - 14.0, base]], 3.0, INK);
    for side in [-1.0f32, 1.0] {
        let kx = cx + side * 78.0;
        c.line(&[[kx, base], [kx, base - 58.0]], 9.0, INK);
        c.circle(kx, base - 58.0, 4.5, INK);
        for (dir, dy, up) in [(-1.0, 22.0, 18.0), (1.0, 32.0, 15.0)] {
            let arm = [kx + dir * 12.0, base - dy];
            c.line(&[[kx, base - dy], arm, [arm[0], arm[1] - up]], 6.0, INK);
            c.circle(arm[0], arm[1] - up, 3.0, INK);
        }
        // Entalhes da goiva.
        for k in 0..5 {
            let y = base - 10.0 - k as f32 * 10.0;
            c.line(&[[kx, y], [kx, y - 5.0]], 1.2, paper);
        }

        let v = |along: f32, across: f32| {
            // Viola inclinada, com o braço apontando para fora.
            let (dx, dy) = (side * 0.62, -0.78);
            [
                cx + side * 21.0 + dx * along - dy * across,
                base - 17.0 + dy * along + dx * across,
            ]
        };
        c.line(&[v(12.0, 0.0), v(50.0, 0.0)], 4.0, INK);
        c.line(&[v(48.0, 0.0), v(57.0, 0.0)], 7.0, INK);
        let [bx, by] = v(0.0, 0.0);
        c.circle(bx, by, 13.0, INK);
        let [ux, uy] = v(14.0, 0.0);
        c.circle(ux, uy, 9.5, INK);
        let [hx, hy] = v(8.0, 0.0);
        c.circle(hx, hy, 4.0, paper);
        c.line(&[v(-7.0, -4.0), v(-7.0, 4.0)], 2.0, paper);
    }

    let row = [x + 14.0, PEDAL_Y + 180.0, PEDAL_W - 25.0, 17.0];
    c.selector(&p.repente_kind, row, INK, paper);
    let y = PEDAL_Y + 201.0;
    c.cycler(
        &p.repente_sync,
        [x + 14.0, y, 86.0, 17.0],
        "SYNC: ",
        INK,
        paper,
    );
    c.toggle_chip(
        &p.repente_duel,
        [x + 103.0, y, 89.0, 17.0],
        "DESAFIO",
        red,
        paper,
    );

    c.title(
        cx,
        PEDAL_Y + 239.0,
        33.0,
        Align2::CENTER_CENTER,
        "REPENTE",
        red,
    );
    c.label(
        cx,
        PEDAL_Y + 262.0,
        11.5,
        Align2::CENTER_CENTER,
        "delay de viola e cordel",
        INK,
    );
    c.footswitch(
        &p.repente_on,
        [cx, PEDAL_Y + 295.0],
        [cx + 56.0, PEDAL_Y + 295.0],
        hex(0xFF4B3A),
    );
}

/// O paredão gravado da Pedra do Ingá, num pedal com as cores da bandeira da Paraíba.
fn inga(c: &Canvas, p: &PindoramaParams, x: f32) {
    let (red, black) = (hex(0xB3131F), hex(0x120D0C));
    pedal_box(c, x, red, black);
    let cx = x + PEDAL_W / 2.0;
    let style = KnobStyle {
        body: black,
        rim: hex(0x3A2C28),
        pointer: YELLOW,
        label: CREAM,
    };
    for (param, dx, label) in [
        (&p.inga_decay, -64.0, "DECAIM."),
        (&p.inga_tone, 0.0, "TOM"),
        (&p.inga_mix, 64.0, "MIX"),
    ] {
        c.knob(param, [cx + dx, PEDAL_Y + 38.0], 21.0, label, style);
    }

    // Paredão de gnaisse à beira do riacho.
    let (stone, groove, shine) = (hex(0xA8988A), hex(0x43362F), hex(0xCDBFB0));
    let top = PEDAL_Y + 82.0;
    c.rect([x + 3.0, top, PEDAL_W - 6.0, 108.0], 0.0, black);
    let crest = [
        [0.0, 16.0],
        [22.0, 9.0],
        [52.0, 5.0],
        [96.0, 3.0],
        [140.0, 5.0],
        [176.0, 10.0],
        [200.0, 19.0],
    ];
    let at = |dy: f32| crest.map(|[u, v]| [x + 3.0 + u, top + v + dy]);
    let foot = crest.map(|[u, _]| [x + 3.0 + u, top + 92.0]);
    c.ribbon(&at(0.0), &foot, shine);
    c.ribbon(&at(3.0), &foot, stone);

    // Cada sulco tem uma borda clara embaixo, como pedra talhada sob o sol.
    let carve = |points: &[[f32; 2]], width: f32| {
        let lit: Vec<_> = points.iter().map(|q| [q[0] + 0.8, q[1] + 1.2]).collect();
        c.line(&lit, width, shine);
        c.line(points, width, groove);
    };
    let dot = |px: f32, py: f32, r: f32| {
        c.circle(px + 0.7, py + 1.1, r, shine);
        c.circle(px, py, r, groove);
    };
    let arc = |px: f32, py: f32, r0: f32, r1: f32, turns: f32| -> Vec<[f32; 2]> {
        (0..=48)
            .map(|i| {
                let t = i as f32 / 48.0;
                let (a, r) = (t * turns * TAU, r0 + (r1 - r0) * t);
                [px + a.cos() * r, py + a.sin() * r]
            })
            .collect()
    };
    // A fileira de pontos que corre no alto do painel.
    for i in 0..17 {
        let u = i as f32 / 16.0;
        let sag = (u * 2.0 - 1.0).powi(2) * 9.0;
        dot(x + 19.0 + u * 168.0, top + 14.0 + sag, 1.9);
    }
    let y = top + 50.0;
    // Espiral.
    carve(&arc(x + 34.0, y, 1.5, 15.0, 2.6), 2.4);
    // Figura de braços abertos.
    let man = x + 69.0;
    c.ring(man + 0.7, y - 15.0, 4.0, 2.2, shine);
    c.ring(man, y - 16.0, 4.0, 2.2, groove);
    carve(&[[man, y - 12.0], [man, y + 7.0]], 2.4);
    carve(
        &[
            [man - 11.0, y - 12.0],
            [man - 9.0, y - 4.0],
            [man + 9.0, y - 4.0],
            [man + 11.0, y - 12.0],
        ],
        2.4,
    );
    carve(
        &[[man - 9.0, y + 18.0], [man, y + 7.0], [man + 9.0, y + 18.0]],
        2.4,
    );
    // Sol de raios longos.
    let sun = x + 105.0;
    for i in 0..12 {
        let (sin, cos) = (i as f32 / 12.0 * TAU).sin_cos();
        carve(
            &[
                [sun + cos * 9.5, y + sin * 9.5],
                [sun + cos * 16.5, y + sin * 16.5],
            ],
            2.0,
        );
    }
    carve(&arc(sun, y, 6.0, 6.0, 1.0), 2.2);
    dot(sun, y, 1.8);
    // Haste com folhas.
    let stem = x + 139.0;
    carve(&[[stem, y - 17.0], [stem, y + 18.0]], 2.4);
    for dy in [-9.0, 0.0, 9.0] {
        carve(
            &[
                [stem - 9.0, y + dy - 6.0],
                [stem, y + dy],
                [stem + 9.0, y + dy - 6.0],
            ],
            2.2,
        );
    }
    // Círculos concêntricos.
    for r in [5.0, 10.5, 16.0] {
        carve(&arc(x + 173.0, y, r, r, 1.0), 2.2);
    }
    // Ziguezague rente à água.
    let zigzag: Vec<_> = (0..=24)
        .map(|i| {
            let dy = if i % 2 == 0 { 0.0 } else { -6.0 };
            [x + 19.0 + i as f32 * 7.0, top + 82.0 + dy]
        })
        .collect();
    carve(&zigzag, 1.8);

    // Riacho Bacamarte.
    c.rect(
        [x + 3.0, top + 90.0, PEDAL_W - 6.0, 18.0],
        0.0,
        hex(0x1E5C6B),
    );
    for (row, shift) in [(0.0, 0.0), (1.0, 2.2)] {
        let ripple: Vec<_> = (0..=40)
            .map(|i| {
                let u = i as f32 / 40.0;
                let dy = 1.4 * (u * 9.0 * TAU + shift).sin();
                [x + 5.0 + u * (PEDAL_W - 10.0), top + 95.0 + row * 7.0 + dy]
            })
            .collect();
        c.line(&ripple, 1.3, hex(0x7CC0C8));
    }

    let row = [x + 15.0, PEDAL_Y + 196.0, PEDAL_W - 27.0, 18.0];
    c.selector(&p.inga_kind, row, CREAM, red);
    let center = Align2::CENTER_CENTER;
    c.title(
        cx + 1.5,
        PEDAL_Y + 239.5,
        31.0,
        center,
        "PEDRA DO INGÁ",
        black,
    );
    c.title(cx, PEDAL_Y + 238.0, 31.0, center, "PEDRA DO INGÁ", CREAM);
    let sub = "reverb do Agreste paraibano";
    c.label(cx, PEDAL_Y + 261.0, 11.5, center, sub, CREAM);

    // Bandeira da Paraíba: um terço preto, dois terços vermelhos e o NEGO.
    let (fx, fy) = (x + 23.0, PEDAL_Y + 283.0);
    c.rect([fx - 1.2, fy - 1.2, 38.4, 26.4], 1.5, CREAM);
    c.rect([fx, fy, 36.0, 24.0], 0.0, hex(0xE0202C));
    c.rect([fx, fy, 12.0, 24.0], 0.0, black);
    c.label(fx + 24.0, fy + 12.0, 7.5, center, "NEGO", Color32::WHITE);
    c.footswitch(
        &p.inga_on,
        [cx, PEDAL_Y + 295.0],
        [cx + 56.0, PEDAL_Y + 295.0],
        YELLOW,
    );
}
