# EDInburgh App

Desktop application for introspecting and playing DAB+ ensembles received as EDI over TCP.
It uses the DAB core library of [EDInburgh](https://github.com/Opendigitalradio/edinburgh) (`dablib`), with [egui](https://github.com/emilk/egui) / eframe for the interface.

Status: work in progress. See [DESIGN.md](DESIGN.md) for the structure and the decisions, and
[IMPLEMENTATION.md](IMPLEMENTATION.md) for the state and the plan.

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

## Usage

- The top bar has the pages (Receiver, Directory, Recorder, Log), the search and the connection. A red dot
  at "Recorder" means that it is recording.
- Search (Ctrl / Cmd + K) finds services by label or SId and ensembles by label, EId or address: in the
  current ensemble, in the results of the last scan of the directory and in the saved connections.
  Up / Down and Enter, or a click, play the service, after connecting to its ensemble if needed.
  With `host:port` it offers to connect. Without a text it shows the recent connections.
- Click a service to show it, double click it or use its button to play it. The service shown
  and the one playing are independent.
- Player: shows the playing service, a click on it goes back to its page. The level meter has the
  peak (bright), RMS (dimmed around it) and peak hold (line and value) in dBFS, measured before the volume
  control. The fields at its end light up when full scale is exceeded, a click resets them.
- The filter above the list (Ctrl / Cmd + F) finds services by label or SId. Enter selects the first
  match, Escape clears it. Data services, e.g. SPI, are in a group of their own below.
- Up / Down: select a service of those listed, Enter: play, Escape: stop.
- Connections: the button at the top right has the address and those used recently. In the Directory they
  can be named, starred and set to start with a service. There are options to reconnect automatically after a loss of the
  connection (also if no data is received for 5 s), and to connect on start.
- Receiver: the services, and tabs for the selected service (DL, DL+, SLS, PAD usage), ensemble, audio,
  signalling and SPI. The line at the bottom has the ensemble, the margin, the number of
  EDI packets and of FIBs with CRC errors (red if there are any) and the receive rate. The margin is how
  early the frames arrive before their time of transmission: the lowest of the last 5 s, negative if late,
  and only as accurate as the clock of the computer. Many streams only have relative timestamps, then it is
  not known.
- Ensemble: the capacity bar shows which of the 864 CUs each sub-channel uses. CUs assigned twice or
  beyond the end are red, sub-channels without a service amber. Click a block to select its service,
  double click to play it. Below are all services as tiles, with slide, DL, PAD rate and level, or as
  a table (PAD in kbit/s, average of 10 s). The programme type (PTY) is in the table and on the page of
  the service, which also tells if it is dynamic, i.e. follows the items within a programme.
- Audio: loudness (EBU R128), true peak, stereo correlation, spectrum in twelfth octaves and
  spectrogram of the service heard.
- Signalling: announcements. At the top those going on, with the sub-channel that carries them and the
  services they interrupt, or (red) why receivers ignore them. Below the types and clusters that each
  service supports, and whether the ensemble allows alarms. Then emergency warnings (EWS): whether the
  ensemble takes part, and alerts with level, area and where they are carried. Tests are marked as such.
  The table of the FIC has how often each FIG is repeated. It is amber if an entry, e.g. the label of a
  service, takes more than 10 % longer than nominal on average: move the mouse over it to see which.
- Recorder: see below.
- SPI > Services: names, descriptions, links, logos and bearers from the service information, for the
  service selected in the list. Logos have the size received, amber if another one was announced.
  Audio services of the ensemble that are not described are listed, as are labels that differ.
- SPI > Schedule: the programmes by day, in the local time signalled for them, with the one on air.
- SPI > Objects: everything in the carousel, also what is only announced yet (dimmed). Objects that are
  invalid (red) or not as announced (amber) come first. Click one to see it as image, text or hex dump.
  A carousel can take several minutes to be received completely.
- Service > PAD: what the PAD is used for. Faults of the encoder in the last 2 minutes are listed in red,
  e.g. X-PAD with a wrong length or CRC errors. The explanation appears when the mouse is over one.
- Service > History: slides and dynamic labels received earlier, for every service of the ensemble,
  not only the one playing. Click a slide to enlarge it.
- Log: the latest messages by level, also those of the decoders. "Copy" copies the list shown.
- Directory: add scan targets as `host:port` or `host:first-last` and scan them on request.
  The connected ensemble is shown right there, as in the Ensemble tab, also if no scan found it. The others
  open with a click and look the same, without levels and PAD: double click a service to connect and play it.
  After a restart they only have a list of services until the next scan or connection. Targets and results are stored with the settings.

### Recorder

Records all audio services of the ensemble at the same time, for the last hour by default. It is off
until started with "Record". The checkbox of a service excludes it.

- One lane per service on a common time axis: dynamic labels, peak (dim) and RMS (bright). Silences
  are marked, level and duration are adjustable, and listed under "Silences".
- The squares above a lane show when a dynamic label (purple) or a slide (turquoise, dim if it is the same
  one again) was received completely. Move the mouse over one to see the slide, or the text with its DL+
  tags. Click a slide to enlarge it, or a label to play from there. When zoomed out, not all are shown.
- Click into a lane to play from there. Click the name of another service to hear it at the same
  moment. The player then has buttons to skip 10 s and to return to the live audio.
- Pinch or Ctrl / Cmd + wheel zooms, dragging or scrolling sideways moves. "Follow" returns to the
  latest audio.
- Recordings can be played after disconnecting, but are only temporary: they are deleted when the
  program ends. A service with 72 kbit/s needs about 32 MB per hour.

## Files

Settings are stored by eframe: `~/Library/Application Support/edinburgh-gui` on macOS,
`~/.local/share/edinburgh-gui` on Linux. Logos and history are in the cache directory,
`~/Library/Caches/edinburgh-gui` or `~/.cache/edinburgh-gui`, which can be deleted while the
program is not running. Recordings are there too, in `recordings`.

## Logging

`-v` for details, `RUST_LOG` overrides the filter. Logs go to stdout. The Log page is independent
of both: it always has the debug messages of the GUI and of `dablib`.

## Licence

GNU General Public License, version 2 or later, see [LICENSE](LICENSE). The decoders require it.

## Third party

AAC is decoded by FAAD2: Code from FAAD2 is copyright (c) Nero AG, www.nero.com.


The font [Figtree](https://github.com/erikdkennedy/figtree) is included under the SIL Open Font
License, also its digits of equal width as a font of their own, see [OFL-Figtree.txt](assets/fonts/OFL-Figtree.txt).

## Packages

The version is a date without leading zeros, `2026.12.17`, or `2026.12.17-rc.1` for a release candidate.
A tag with the version in `Cargo.toml`, `v2026.12.17-rc.1`, builds packages for macOS (Apple silicon and Intel, from
macOS 11), Linux (x86_64, as recent as Ubuntu 24.04) and Windows (x86_64, not signed), and attaches them to a
draft release. Started by hand, the workflow "Release" only builds the packages.

`make package-macos` builds the disk image for macOS on this computer, without notarization. The head of
[macos-bundle.sh](scripts/macos-bundle.sh) has the variables to sign and notarize it. The workflow needs these secrets:

| Secret | Content |
| --- | --- |
| `MACOS_CERTIFICATE` | Developer ID Application with its private key, `.p12` in base64 |
| `MACOS_CERTIFICATE_PASSWORD` | password of the `.p12` |
| `NOTARY_KEY` | API key of App Store Connect, content of the `.p8` |
| `NOTARY_KEY_ID`, `NOTARY_ISSUER` | IDs of the key and of its issuer |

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
