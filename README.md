<h1 align="center">
    <img src="https://raw.githubusercontent.com/Yrrrrrf/sonar/main/resources/img/sonar.png" alt="Sonar Icon" width="128">
    <div>Sonar</div>
</h1>

<div align="center">

[![GitHub](https://img.shields.io/badge/github-Yrrrrrf%2Fsonar-58A6FF?logo=github)](https://github.com/Yrrrrrf/sonar)
[![Crates.io](https://img.shields.io/crates/v/sonar.svg?logo=rust)](https://crates.io/crates/sonar)
[![Docs.rs](https://img.shields.io/badge/docs.rs-sonar-66c2a5)](https://docs.rs/sonar)
[![Crates.io Downloads](https://img.shields.io/crates/d/sonar)](https://crates.io/crates/sonar)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

</div>

Sonar is a Rust project exploring **data transmission using audio signals**. It aims to enable communication across air-gapped systems or in environments where traditional networking is not an option, using only standard microphones and speakers.

We're building a modular system with different sound encoding techniques (like FSK and BPSK) and a layered approach to structure the data for reliable transfer. The project includes a command-line tool to easily send and listen for these audio-based messages.

> **This project is currently in an active prototyping and development phase.** Many features are experimental and APIs are subject to change.

## Installation

```bash
cargo install sonar
```

## Usage

```rust
use sonar::modem::FSK;
use sonar::phy::SonarPhyConfig;

let link = || sonar::acoustic_link(Box::new(FSK::default()), SonarPhyConfig::default());
let audio = link().send(b"hello")?;              // f32 samples at 48 kHz
assert_eq!(link().receive(&audio), [&b"hello"[..]]);
```

Sonar is the **physical layer** of a [dtp](https://github.com/Yrrrrrf/dtp) stack (re-exported
as `sonar::dtp`): it turns bytes into UART-style characters over FSK (default: 300 baud,
1200/2400 Hz) or differential BPSK, and finds and tracks them in incoming audio. Everything
above that comes from dtp: `AcousticLink` is dtp's CRC-16 `Framer` (up to 255 bytes per frame)
on top of `SonarPhy`, and dtp's `Fragmenter` and `StopAndWait` add larger messages and
reliable delivery. Feed `receive` audio in chunks of any size; it returns only frames whose
CRC matches.

```text
dtp:   Fragmenter → StopAndWait → Framer (sync · len · payload · CRC)
sonar:                            SonarPhy (start · 8 bits · stop) → FSK/BPSK → audio
```

> Development uses dtp from `../dtp` (path dependency); publishing sonar needs that dtp
> version on crates.io first.

## Examples

| Example    | What it does                                                         |
| ---------- | -------------------------------------------------------------------- |
| `simulate` | Offline channel with noise; no audio hardware needed                 |
| `loopback` | Send/receive over real speakers and microphones (TX, RX, or both)    |
| `monitor`  | Live input level meter                                               |
| `devices`  | List audio devices and the stream config sonar would use             |

```bash
just run                      # pick an example (inline gum choose; fzf if gum is missing)
just run simulate -- "hi" 0.4 # message, noise amplitude
```

## Development

Recipes live in [`justfile`](./justfile) and [`scripts/`](./scripts/) (`nix develop` provides
just, nushell, gum, fzf and cargo-llvm-cov). `just` lists them; `just menu` picks one.

| Recipe                         | Does                                                       |
| ------------------------------ | ---------------------------------------------------------- |
| `just test [filter]`           | Unit, integration and doc tests                            |
| `just check`                   | `fmt` → `lint` (clippy, `-D warnings`) → `types` → `audit` (unused deps) → `health` (docs) |
| `just ci`                      | `test`, then `check`                                       |
| `just build` / `just preview`  | CI, then release examples + docs / open the docs           |
| `just prepare` / `just cycle`  | `cargo clean` + fetch / prepare, then build                |

## License

This project is licensed under the MIT License - see the [LICENSE](./LICENSE) file for details.