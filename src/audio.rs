//! Escolha da placa de som no app avulso. Numa DAW nada disto roda: quem cuida do áudio é ela.

use crate::Pindorama;
use cpal::SupportedBufferSize;
use cpal::traits::{DeviceTrait, HostTrait};
use nice_plug::prelude::nice_export_standalone_with_args;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::{env, fs, io};

/// Dispositivos pelo nome. Sem entrada, a guitarra fica desligada; sem saída, vale a padrão do
/// Windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub input: Option<String>,
    pub output: Option<String>,
}

#[derive(Clone)]
pub struct Session {
    pub choice: Choice,
    /// Nada foi escolhido ainda.
    pub first_run: bool,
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
        error: None,
    };
    *SESSION.lock().unwrap() = Some(session.clone());

    let args: Vec<String> = env::args().collect();
    let args = if args.len() > 1 {
        Ok(args)
    } else {
        backend_args(&choice)
    };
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
    (
        host.input_devices()
            .map_or(vec![], |d| d.filter_map(name).collect()),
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

fn format(choice: &Choice) -> String {
    let line = |device: &Option<String>| device.clone().unwrap_or_default();
    format!(
        "entrada={}\nsaida={}\n",
        line(&choice.input),
        line(&choice.output)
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
    }
}

/// A entrada WASAPI só aceita a taxa e o bloco em que a placa já está; a saída converte. Por
/// isso o formato vem da entrada, quando há uma.
fn backend_args(choice: &Choice) -> Result<Vec<String>, String> {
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
        "--input-latency=0.03".into(),
    ];
    args.extend(choice.input.iter().map(|d| format!("--input-device={d}")));
    args.extend(choice.output.iter().map(|d| format!("--output-device={d}")));
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_choice_comes_back_the_same() {
        let full = Choice {
            input: Some("INPUT 1/2 (Volt 276)".into()),
            output: Some("Saída = fones".into()),
        };
        for choice in [full, Choice::default()] {
            assert_eq!(parse(&format(&choice)), choice);
        }
    }
}
