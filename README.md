# EDInburgh App

Desktop application for introspecting and playing DAB+ ensembles received as EDI over TCP.
It uses the DAB core library of [EDInburgh](https://github.com/Opendigitalradio/edinburgh) (`dablib`), with [egui](https://github.com/emilk/egui) / eframe for the interface.

Status: work in progress.

| Document | About |
| --- | --- |
| [Usage](docs/usage.md) | all pages and tabs, recorder, files, logging |
| [Design](docs/design.md) | structure and reasons for decisions |
| [Implementation](docs/implementation.md) | state, plan, live sources |
| [Releases](docs/release.md) | versions, packages, signing for macOS |
| [References](docs/refs.md) | repositories and standards |

## Run

```shell
cargo run --release
cargo run --release -- --addr edi-proxy-ch-1.digris.net:8855
cargo run --release -- --addr edi-proxy-ch-1.digris.net:8855 --sid 0x4DA4
```

Without `--addr` the last used address is filled in under "Connect", but not connected. With `--sid` or
`--scid` the service is played as soon as it is known. `--help` lists all options.

The [air receiver](https://github.com/Opendigitalradio/edinburgh/tree/next/air-receiver) can be used as a source with its EDI/TCP address:
`--addr 127.0.0.1:9201`.

On Linux the ALSA development files are needed, as for the CLI. JACK output: build with
`--features jack` and start with `--jack`.

## Licence

GNU General Public License, version 2 or later, see [LICENSE](LICENSE). The decoders require it.

## Third party

AAC is decoded by FAAD2: Code from FAAD2 is copyright (c) Nero AG, www.nero.com.

The font [Figtree](https://github.com/erikdkennedy/figtree) is included under the SIL Open Font
License, also its digits of equal width as a font of their own, see [OFL-Figtree.txt](assets/fonts/OFL-Figtree.txt).

## Checks

```shell
make verify    # format, clippy and tests, also separately: make fmt, clippy, test
```

A test against a live ensemble is ignored by default. It needs an audio device, playback is
muted, and the ensemble has to carry DL and SLS:

```shell
EDI_ADDR=edi-proxy-ch-1.digris.net:8855 cargo test -p edinburgh-app-core -- --ignored
```

Pictures of the UI with a live ensemble, without opening a window (the first build takes some minutes):

```shell
make render
```
