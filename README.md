# Pindorama

Plugin VST3 de guitarra em Rust: um amp valvulado e cinco pedais, cada um com uma referência
da cultura brasileira.

    guitarra → TROPICÁLIA → MANGUEBEAT → TRIO ELÉTRICO → BONFIM → REPENTE → PEDRA DO INGÁ

Essa é a ordem de fábrica; dá para mudar arrastando.

| Peça | Inspirado em | Referência |
|---|---|---|
| **Tropicália** | Fuzz Face | O fuzz dos Mutantes e a Tropicália de 1968 |
| **Manguebeat** | Big Muff | Chico Science & Nação Zumbi, caranguejo e parabólica |
| **Trio Elétrico** | Orange com caixa 4x12 | Dodô e Osmar, Salvador, 1950 |
| **Bonfim** | chorus de três vozes | As fitinhas do Senhor do Bonfim, em Salvador |
| **Repente** | delays da TC Electronic | Cantoria de viola e xilogravura de cordel |
| **Pedra do Ingá** | reverbs da Universal Audio | As gravuras rupestres de Ingá, na Paraíba |

## Compilar e instalar

```powershell
.\empacotar.ps1                # gera dist\Pindorama.vst3 e dist\Pindorama.exe
.\empacotar.ps1 -Instalar      # também copia para a pasta VST3 (PowerShell como administrador)
.\empacotar.ps1 -InstalarApp   # instala o app, com atalhos no menu Iniciar e na área de trabalho
```

O `rust-toolchain.toml` fixa o Rust 1.95, exigido pelo egui 0.37. O `Pindorama.exe` é a versão
que roda sem DAW. Na primeira vez ele abre o menu **Configurações**, onde você escolhe a entrada, o
canal da guitarra, a latência e a saída de som; a escolha fica em `Pindorama.cfg`, ao lado do programa.
Os botões e pedais voltam como estavam quando o app foi fechado.

### ASIO (opcional)

Com ASIO o app deixa escolher o tamanho do buffer e responde mais rápido. O `empacotar.ps1` o
inclui quando encontra estas duas pastas, que não vão para o repositório:

- `ferramentas\ASIOSDK`: o [kit ASIO da Steinberg](https://www.steinberg.net/asiosdk).
- `ferramentas\llvm`: `bin\libclang.dll` e `lib\clang` do [LLVM](https://github.com/llvm/llvm-project/releases).

O kit é licenciado pela Steinberg (licença própria ou GPLv3). Para distribuir um `Pindorama.exe`
com ASIO é preciso cumprir uma das duas. ASIO é marca da Steinberg Media Technologies GmbH.

## Uso

- Arraste os botões na vertical. Shift dá ajuste fino, duplo clique volta ao padrão.
- Arraste as peças na faixa do topo para mudar a ordem dos pedais e do amp. Clique duplo volta à
  ordem de fábrica. A caixa 4x12 anda junto com o amp. Fuzz, Muff e amp são mono.
- O medidor de **entrada** mostra o que chega da placa, antes do botão; o de **saída**, o que sai
  do plugin. Se aparecer CLIPPING na entrada, baixe o ganho da placa.
- **Afinador** abre um afinador cromático (lá = 440 Hz) e silencia a saída até ser fechado.
- **Afinador ao vivo**, no letreiro do amp, liga um afinador pequeno que acompanha o que você toca
  sem cortar o som. Ele ouve uma nota por vez e continua ligado na próxima vez que abrir.
- **Desafio**, no Repente, alterna as repetições entre esquerda e direita.
- **Sync** segue o andamento da DAW e ignora o botão de tempo.
- Desligue a **Caixa 4x12** para usar o seu próprio IR.
- Desligar o Repente ou a Pedra do Ingá deixa a cauda terminar.

## O que é modelo e o que é aproximação

- **Tropicália**: o circuito de dois transistores de germânio, resolvido por análise nodal.
- **Manguebeat**: estágios com diodos na realimentação e o controle de tom passivo, a partir dos
  valores de componentes conhecidos do Big Muff.
- **Trio Elétrico**: três estágios 12AX7 pelas equações de Koren e tone stack FMV exato. Os
  valores foram escolhidos para a voz de médios cheios; não é a cópia de um esquema da Orange.
  Potência e caixa são aproximações.
- **Repente e Pedra do Ingá**: algoritmos próprios no estilo dos originais, não o código deles.

Os estágios não lineares rodam com sobreamostragem de 4x.

## Módulos

| Arquivo | Papel |
|---|---|
| `src/dsp/fuzz.rs` | os dois fuzzes |
| `src/dsp/amp.rs` | amp e caixa |
| `src/dsp/modulation.rs` | chorus e delay |
| `src/dsp/reverb.rs` | mola, placa e salão |
| `src/dsp/mod.rs` | a cadeia completa |
| `src/audio.rs` | placa de som do app sem DAW |
| `src/editor/` | interface egui, toda desenhada em vetor |
| `src/lib.rs` | parâmetros e casca VST3 |

Orange, Big Muff, Fuzz Face, Universal Audio e TC Electronic são marcas dos seus donos, citadas
só como inspiração. Este projeto não tem vínculo com elas.
