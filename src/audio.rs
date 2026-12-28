//! Escolha da placa de som no app avulso. Numa DAW nada disto roda: quem cuida do áudio é ela.

use crate::{Pindorama, PindoramaParams};
use cpal::SupportedBufferSize;
use cpal::traits::{DeviceTrait, HostTrait};
use nice_plug::prelude::{Params, nice_export_standalone_with_args};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::{env, fs, io};

/// Dispositivos pelo nome; os ASIO levam o prefixo [`ASIO`] e fazem também a saída. Sem entrada, a guitarra fica desligada; sem saída, vale a padrão do
/// Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub input: Option<String>,
    pub output: Option<String>,
    /// Canal da guitarra numa entrada estéreo, a partir de 0. `None` mistura os dois.
    pub channel: Option<usize>,
    /// Folga entre a entrada e a saída. Menor responde mais rápido, mas pode picotar.
    pub latency_ms: u32,
    /// Bloco em amostras. Só vale com ASIO: fora dele o Windows fixa o tamanho.
    pub buffer: u32,
}

pub const ASIO: &str = "ASIO: ";
pub const LATENCIES_MS: [u32; 7] = [2, 5, 10, 15, 20, 30, 60];
pub const BUFFERS: [u32; 6] = [32, 64, 128, 256, 512, 1024];

impl Choice {
    pub fn asio(&self) -> Option<&str> {
        self.input.as_deref()?.strip_prefix(ASIO)
    }
}

impl Default for Choice {
    fn default() -> Self {
        parse("")
    }
}

#[derive(Clone)]
pub struct Session {
    pub choice: Choice,
    /// Nada foi escolhido ainda.
    pub first_run: bool,
    /// Bloco em uso, em amostras, e a taxa.
    pub buffer: Option<(u32, u32)>,
    /// Por que o app está sem som.
    pub error: Option<String>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// `None` quando o Pindorama roda como plugin.
pub fn session() -> Option<Session> {
    SESSION.lock().unwrap().clone()
}

/// Abre o app. Argumentos de linha de comando, se houver, valem mais que a escolha salva.
pub fn run_standalone() {
    let saved = config_path().and_then(fs::read_to_string).ok();
    let choice = saved.as_deref().map(parse).unwrap_or_default();
    let mut session = Session {
        choice: choice.clone(),
        first_run: saved.is_none(),
        buffer: None,
        error: None,
    };
    let args: Vec<String> = env::args().collect();
    let args = if args.len() > 1 {
        Ok(args)
    } else {
        backend_args(&choice).map(|(args, buffer)| {
            session.buffer = Some(buffer);
            args
        })
    };
    *SESSION.lock().unwrap() = Some(session.clone());
    let started = args.map(nice_export_standalone_with_args::<Pindorama, _>);
    let error = match started {
        Ok(true) => return,
        Ok(false) => "A placa de som recusou a conexão. Escolha outra entrada ou saída.".into(),
        Err(error) => error,
    };
    // Abre mesmo sem som, para a pessoa ver o motivo e poder trocar a placa.
    session.error = Some(error);
    *SESSION.lock().unwrap() = Some(session);
    nice_export_standalone_with_args::<Pindorama, _>(["pindorama", "-b", "dummy"].map(Into::into));
}

/// Nomes das entradas e das saídas ligadas agora.
pub fn devices() -> (Vec<String>, Vec<String>) {
    let host = cpal::default_host();
    let name = |d: cpal::Device| Some(d.description().ok()?.name().to_string());
    let asio = asio_drivers().into_iter().map(|d| format!("{ASIO}{d}"));
    (
        host.input_devices()
            .map_or(vec![], |d| d.filter_map(name).collect::<Vec<_>>())
            .into_iter()
            .chain(asio)
            .collect(),
        host.output_devices()
            .map_or(vec![], |d| d.filter_map(name).collect()),
    )
}

/// Salva a escolha e troca este processo por um novo, já na placa certa.
pub fn save_and_restart(choice: &Choice) -> io::Result<()> {
    fs::write(config_path()?, format(choice))?;
    Command::new(env::current_exe()?).spawn()?;
    std::process::exit(0);
}

fn config_path() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_extension("cfg"))
}

fn knobs_path() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_extension("botoes"))
}

/// Volta os botões para onde estavam quando o app foi fechado.
pub fn restore_knobs(params: &PindoramaParams) {
    if let Ok(text) = knobs_path().and_then(fs::read_to_string) {
        apply_knobs(params, &text);
    }
}

pub fn save_knobs(knobs: &str) -> io::Result<()> {
    fs::write(knobs_path()?, knobs)
}

/// Uma linha `id=valor` por parâmetro, com o valor de 0 a 1.
pub fn describe_knobs(params: &PindoramaParams) -> String {
    let line = |(id, param, _)| {
        let param: nice_plug::prelude::ParamPtr = param;
        // SAFETY: o ponteiro vem de `params`, que continua emprestado aqui.
        let value = unsafe { param.unmodulated_normalized_value() };
        format!("{id}={value}\n")
    };
    params.param_map().into_iter().map(line).collect()
}

/// Ignora linhas estragadas ou desconhecidas; esses botões ficam no padrão.
fn apply_knobs(params: &PindoramaParams, text: &str) {
    for (id, param, _) in params.param_map() {
        let saved = text.lines().filter_map(|l| l.split_once('='));
        let value = saved
            .filter(|(key, _)| *key == id)
            .find_map(|(_, v)| v.trim().parse::<f32>().ok())
            .filter(|v| (0.0..=1.0).contains(v));
        if let Some(value) = value {
            // SAFETY: como em `describe_knobs`.
            unsafe { param._internal_set_normalized_value(value) };
        }
    }
}

fn format(choice: &Choice) -> String {
    let line = |device: &Option<String>| device.clone().unwrap_or_default();
    format!(
        "entrada={}\nsaida={}\ncanal={}\nlatencia={}\nbuffer={}\n",
        line(&choice.input),
        line(&choice.output),
        line(&choice.channel.map(|c| (c + 1).to_string())),
        choice.latency_ms,
        choice.buffer
    )
}

fn parse(text: &str) -> Choice {
    let value = |key: &str| {
        let value = text.lines().find_map(|l| l.strip_prefix(key))?.trim();
        (!value.is_empty()).then(|| value.to_string())
    };
    Choice {
        input: value("entrada="),
        output: value("saida="),
        channel: match value("canal=").as_deref() {
            Some("1") => Some(0),
            Some("2") => Some(1),
            _ => None,
        },
        latency_ms: value("latencia=")
            .and_then(|v| v.parse().ok())
            .filter(|ms| LATENCIES_MS.contains(ms))
            .unwrap_or(30),
        buffer: value("buffer=")
            .and_then(|v| v.parse().ok())
            .filter(|frames| BUFFERS.contains(frames))
            .unwrap_or(128),
    }
}

/// A entrada WASAPI só aceita a taxa e o bloco em que a placa já está; a saída converte. Por
/// isso o formato vem da entrada, quando há uma.
fn backend_args(choice: &Choice) -> Result<(Vec<String>, (u32, u32)), String> {
    if let Some(driver) = choice.asio() {
        return asio_args(driver, choice);
    }
    let host = cpal::default_host();
    let named = |d: &cpal::Device, name: &str| d.description().is_ok_and(|n| n.name() == name);
    let config = if let Some(name) = &choice.input {
        host.input_devices()
            .ok()
            .and_then(|mut all| all.find(|d| named(d, name)))
            .ok_or_else(|| format!("A entrada “{name}” não está conectada."))?
            .default_input_config()
    } else {
        match &choice.output {
            Some(name) => host
                .output_devices()
                .ok()
                .and_then(|mut all| all.find(|d| named(d, name)))
                .ok_or_else(|| format!("A saída “{name}” não está conectada."))?,
            None => host
                .default_output_device()
                .ok_or("O Windows não tem nenhuma saída de som ligada.")?,
        }
        .default_output_config()
    }
    .map_err(|e| format!("A placa de som não respondeu: {e}"))?;

    // Entrada mono usa o segundo layout do plugin (1 → 2).
    let layout = match config.channels() {
        1 if choice.input.is_some() => 2,
        n if n > 2 && choice.input.is_some() => {
            return Err(format!(
                "A entrada tem {n} canais; só mono e estéreo servem."
            ));
        }
        _ => 1,
    };
    let rate = config.sample_rate();
    let period = match config.buffer_size() {
        SupportedBufferSize::Range { min, max } => (rate / 100).clamp(*min, *max),
        SupportedBufferSize::Unknown => rate / 100,
    };
    let mut args = vec![
        "pindorama".into(),
        "--backend=wasapi".into(),
        format!("--audio-layout={layout}"),
        format!("--sample-rate={rate}"),
        format!("--period-size={period}"),
        format!("--input-latency={}", choice.latency_ms as f32 / 1000.0),
    ];
    args.extend(choice.input.iter().map(|d| format!("--input-device={d}")));
    args.extend(choice.output.iter().map(|d| format!("--output-device={d}")));
    Ok((args, (period, rate)))
}

#[cfg(all(windows, feature = "asio"))]
fn asio_drivers() -> Vec<String> {
    asio_sys::Asio::new().driver_names()
}

#[cfg(not(all(windows, feature = "asio")))]
fn asio_drivers() -> Vec<String> {
    vec![]
}

#[cfg(not(all(windows, feature = "asio")))]
fn asio_args(_: &str, _: &Choice) -> Result<(Vec<String>, (u32, u32)), String> {
    Err("Esta versão do Pindorama foi compilada sem ASIO.".into())
}

/// Mantém a taxa em que o driver já está, para não mexer no som dos outros programas.
#[cfg(all(windows, feature = "asio"))]
fn asio_args(name: &str, choice: &Choice) -> Result<(Vec<String>, (u32, u32)), String> {
    let failed = |_| format!("O driver ASIO “{name}” não abriu. Outro programa pode estar usando.");
    let asio = asio_sys::Asio::new();
    let driver = asio.load_driver(name).map_err(|e| failed(e.to_string()))?;
    let inputs = driver.channels().map_err(|e| failed(e.to_string()))?.ins;
    let rate = driver.sample_rate().map_err(|e| failed(e.to_string()))? as u32;
    let range = driver
        .buffersize_range()
        .map_err(|e| failed(e.to_string()))?;
    // Alguns drivers só informam a taxa depois de começar a tocar.
    let rate = if rate == 0 { 48000 } else { rate };
    let period = choice.buffer.clamp(range.min as u32, range.max as u32);
    let args = vec![
        "pindorama".into(),
        "--backend=asio".into(),
        format!("--audio-layout={}", if inputs == 1 { 2 } else { 1 }),
        format!("--sample-rate={rate}"),
        format!("--period-size={period}"),
        format!("--input-latency={}", choice.latency_ms as f32 / 1000.0),
        format!("--input-device={name}"),
        format!("--output-device={name}"),
    ];
    Ok((args, (period, rate)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_come_back_where_they_were_left() {
        let moved = PindoramaParams::default();
        for (i, (_, param, _)) in moved.param_map().into_iter().enumerate() {
            unsafe { param._internal_set_normalized_value((i % 4) as f32 / 3.0) };
        }
        let saved = describe_knobs(&moved);
        let reopened = PindoramaParams::default();
        assert_ne!(describe_knobs(&reopened), saved);
        apply_knobs(&reopened, &saved);
        assert_eq!(describe_knobs(&reopened), saved);

        let untouched = PindoramaParams::default();
        apply_knobs(&untouched, "amp_gain=NaN\namp_bass=7\nlixo\noutro=0.3\n");
        assert_eq!(
            describe_knobs(&untouched),
            describe_knobs(&PindoramaParams::default())
        );
    }

    #[test]
    fn saved_choice_comes_back_the_same() {
        let full = Choice {
            input: Some("INPUT 1/2 (Volt 276)".into()),
            output: Some("Saída = fones".into()),
            channel: Some(1),
            latency_ms: 15,
            buffer: 64,
        };
        for choice in [full, Choice::default()] {
            assert_eq!(parse(&format(&choice)), choice);
        }
    }
}
