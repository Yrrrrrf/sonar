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

```bash
sonar            # listen
sonar "hello"    # send, from another machine
```

```rust
use sonar::prelude::*;

fn main() -> Result<()> {
    let mut link = Link::new(Sound::new(Fsk::default())); // default devices, CRC-16
    link.send("hello")?;
    link.listen(|message| println!("{}", message.text()))
}
```

Each call swaps one part. Both ends must use the same setup; `protocol!` gives one a name:

```rust
let sound = Sound::new(Fsk { mark: 3_000.0, ..Default::default() }).output("USB Speaker").volume(0.6);
let link = Link::new(sound).check(Crc32).fec(Hamming74);

protocol! {
    /// Noisy rooms.
    Rugged { over: Sound::new(Fsk::default()), check: Crc32, fec: Hamming74 }
}
let link = Rugged::open();
```

| Part             | Trait    | Included (default first)                 |
| ---------------- | -------- | ---------------------------------------- |
| Modulation       | `Modem`  | `Fsk`, `Dbpsk`                           |
| Medium           | `Medium` | `Sound`, `Simulated`, `Loopback`         |
| Error detection  | `Check`  | `Crc16`, `Crc8`, `Crc32`, `NoCheck`      |
| Error correction | `Fec`    | `NoFec`, `Hamming74`, `Repetition`       |

### Your own algorithm

Implement the trait and use it; there is nothing to register. `part!` writes the struct, its
`Default` and the `impl` header:

```rust
part! {
    /// What it is good for.
    Modem for MyModem { tone: f32 = 2_400.0 };

    fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32> { /* math */ }
    fn detect(&self, signal: Signal, samples: &[f32]) -> Symbol { /* math */ }
}

let link = Link::new(Sound::new(MyModem::default()));
sonar::testing::assert_modem(MyModem::default()); // one-line test
```

[`tests/custom.rs`](./tests/custom.rs) has a complete one, with two bits per symbol.

### How it fits together

Sonar is the acoustic half of a [dtp](https://github.com/Yrrrrrf/dtp) stack (re-exported as
`sonar::dtp`), which provides the checks, corrections, framing and links.

```text
dtp:   Link → Framer (sync · len · payload · check, with error correction)
sonar: Sound / Simulated → SonarPhy (start · data · stop) → Modem → audio
```

A message holds up to 255 bytes and is sent once, without acknowledgement. dtp's `Fragmenter`
and `StopAndWait` provide larger messages and retransmission, but are not wired into `Link` yet.

> Development uses dtp from `../dtp` (path dependency); publishing sonar needs that dtp
> version on crates.io first.

## Examples

| Example    | What it does                                                         |
| ---------- | -------------------------------------------------------------------- |
| `chat`     | Send a message, or listen for them                                   |
| `beacon`   | Send a numbered message on a fixed output every few seconds          |
| `simulate` | Every modem over a noisy simulated room; no audio hardware needed    |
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