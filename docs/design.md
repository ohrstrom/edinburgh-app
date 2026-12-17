# EDInburgh App: design notes

```text
        backend thread (tokio, current thread)                  main thread (egui)

EDI/TCP -> Framer -> DabSource -> event bus -> State  <-------- panels read it each frame
                                      |         (mutex)
                                      v                         panels request changes
                                    Player <------------------- Command channel
```

## Organization

`core/` (`edinburgh-app-core`) has everything that does not depend on the UI toolkit:

- `cli.rs`: arguments, logging.
- `backend.rs`: connection, decoding and event handling on a thread of its own.
- `framing.rs`: TCP byte stream to AF packets.
- `model.rs`: `State`, everything known about the ensemble, and how events change it.
- `logs.rs`: a `tracing` layer that keeps the latest messages for the UI.
- `history.rs`: texts and slides received earlier, by service.
- `cache.rs`: logos and history on disk.
- `scan.rs`: search for ensembles on ranges of ports.
- `spi.rs`: objects of the carousel with checks, schedules by service.
- `announcements.rs`: why receivers ignore an announcement, texts.
- `fic.rs`: names of the FIGs, those repeated too slowly.
- `capacity.rs`: use of the CUs, with gaps and conflicts.
- `recorder.rs`: recording of all services, with levels for display.
- `analysis.rs`: loudness and spectrum of the audio played.
- `audio.rs`: AAC decoding (faad2) and playback (rodio).
- `meter.rs`, `pad.rs`, `format.rs`: level meter, PAD usage and texts for display.
- `timing.rs`: margin of the EDI frames.
- `update.rs`, `update/macos.rs`: newer releases on GitHub, replacing the app on macOS.
- `testing.rs`: synthetic EDI for tests (feature `testing`).

`src/` is the egui interface:

- `main.rs`: window.
- `app.rs`: `eframe::App`, panel layout, keyboard, persisted settings.
- `ui/theme.rs`, `ui/widgets.rs`: colors, small building blocks.
- `ui/icons.rs`: icons, painted from lines.
- `ui/header.rs`, `ui/search.rs`: top bar, status line, search.
- `ui/update.rs`: version in the status line, offer of an update.
- `ui/`: otherwise one file per panel. Panels read `State`, write only `View` (selection, tab, textures)
  and push `Command`s.

## Decisions

**Own repository.** Started in `gui/` of [EDInburgh](https://github.com/Opendigitalradio/edinburgh) and moved here. The decoder
stays there: its crate `dablib` is used from the branch `next`. Changes to the decoder are made there, and must not break the CLI, web UI and bindings.

**egui 0.38 with glow.** `ref/rtrack/rtrack-gui` uses 0.36; the structure (one `App`, modules
per panel, `Panel::…show(ui)`) is the same. rtrack owns its core in the app and calls it
directly. Here the input is a network stream that also has to be processed while the window is
hidden and not painted, hence the backend thread.

**Own look with plain egui widgets.** `ui/theme.rs` sets two palettes through the styles of egui
(brand for main actions and selection, live green, mark turquoise for progress, amber and red for
warnings and errors; waveforms and spectra have the text color, so white on dark),
`ui/widgets.rs` has a few helpers (card, badge, segmented tabs, primary button). Keyboard and
screen reader support come from egui, widgets painted here have to report their name and state.
The shapes follow [craft-launcher](https://github.com/storytold/craft-launcher), also made with egui
(reference in `ref/`, no code taken): Figtree with real weights from one variable font, square
corners, thin borders on layered surfaces instead of shadows, joined tabs with an accent line, small
capitals for titles, line icons. On macOS the top bar is the title bar, elsewhere the
one of the system stays. [egui-shadcn](https://github.com/pjankiewicz/egui-shadcn)
was tried and dropped: unpublished, young and behind the current egui. No code of it is used.

**One search for everything.** It ranks the current ensemble first, then what the last scan found, then
saved connections. It does not scan by itself: results are as old as the last scan, and a service that is
gone by then is simply not played after connecting. The filter of the service list stays, as it
narrows the list instead of leading elsewhere.

**State behind a mutex, not events to the UI.** An event queue would grow while nothing is
painted. The lock is held while the panels are built, not while painting. Images are decoded
before taking it. The backend signals changes, the UI limits the repaints
to 20 per second; while playing or showing the tiles it repaints at 30 per second for the meters.

**One backend per process.** `dablib::dab::bus::init_event_bus` panics on a second call. The
backend therefore lives as long as the app, and each connection gets a new `DabSource`. Events
are taken right after each `feed`, so none of an old connection can show up later.

**Framing.** Based on `EdiFrameExtractor`, with the parts it leaves to the caller: garbage
without any sync magic is skipped (the read loop in the CLI takes that for a closed connection),
implausible lengths are treated as a false sync, and packets with a wrong CRC are dropped
and counted. Their FIBs are never decoded, so they are not part of the FIB errors. Bytes skipped to find the
sync are not counted.

**Selected and playing are separate.** In the CLI and web UI selecting means playing. Here
services can be inspected while listening to another one. A component is identified by SId and
SubChId, since packet mode services can share a sub-channel. When a service moves to another
sub-channel, playback follows it.

**Audio.** Playback starts with 300 ms queued and again after an underrun. More than 3 s
queued are dropped. Sources may start with a burst of old data: `edi-proxy-ch-1` delivers
about 2.5 s, which then stay as latency until another service is played. Levels are stored with
the time they are heard, so the meter matches the audio. A missing audio device or an
unsupported format is shown as an error and stops playback only.

**History.** Kept by ECC and SId, so it continues when a service moves to another mux. Content
seen again within 10 minutes counts for the same entry, as many services alternate between a few
texts or slides. Limits: 200 texts and 50 slides per service, 7 days. Slides stay compressed and
are decoded when they come into view. `dablib` reports a slide each time it is received, but a
text only when it changes.

**Cache.** Plain files written by a thread of their own, the history every 30 seconds and on exit.
Images are stored once by MD5 and removed on the next start when nothing refers to them. Only a
cache: unreadable files are ignored. Logos from the cache are shown until one is received.

**Recorder.** Audio is stored as received (AAC, files of about a minute) and decoded by a thread of
its own for the levels only: peak and RMS for every 40 ms, kept in memory, and again for every second
for long periods. The clock is the number of EDI frames (24 ms), not the time of arrival, so all
services are aligned whatever the network does. Packets dropped because of CRC errors count as well,
and after a reconnect it is set forward to the wall clock: both leave a gap. The time displayed is that of
arrival, not of the ensemble. DL and slides are placed at the time they were received completely. The images
are read from the cache when they are shown, and only kept in memory if there is no cache. Each process has
its own directory with a lock file: directories of crashed processes are removed at the next recording.
Recording 17 services takes about 8 % of a core (Apple Silicon, optimized build).

**Level meters.** `core/src/meter.rs` has the values and the scale, `bar` in `src/ui/meter.rs` paints one channel
into any place, horizontal or vertical: the player and the tiles use both. Values follow the
[x42 meters](https://x42-plugins.com/x42/x42-meters): the peak falls by 13.3 dB/s, the RMS is integrated over
about 600 ms, colors change at -9 and -3 dBFS. The peak is the sample peak, the true peak is in the Audio
tab. Peaks are held for 2 s. The scale has more room at the top than the one of IEC 60268-18. The tiles have
one bar with the louder channel, from levels of 120 ms.

**Ensemble in the directory.** The connected ensemble is shown in its entry with the same panel as in the
Ensemble tab. The others use it as well, with a `State` that has only the ensemble and its logos
(`State::offline`): there is one connection at a time, so no levels and no PAD. Their `Ensemble` is the one
last received, by the scan or while connected (`Scan::ensembles`). It is in memory only, as the types of
`dablib` cannot be deserialized. `Found` is the part that is stored.

**Announcements.** Which services are interrupted is decided by `dablib` (TS 103 176, 7.3 to 7.6). An
announcement that interrupts none is shown with the reason, as it is a fault of the signalling.

**Repetition of the FIGs.** Measured by `dablib` for every entry over 10 s. The average of the slowest entry is
compared with the nominal interval, not the longest one, as that is exceeded now and then in good ensembles.
Those measured are at most 1 % above nominal, hence the limit of 10 %.

**Levels of all services** on the tiles come from the same thread. It decodes everything only while
the tiles are shown, without writing files (`Command::Monitor`).

**Spectrum.** Twelfth octaves with a window of 16384 samples below 250 Hz and 8192 above. The lowest
bands are narrower than what that resolves, so neighbours look alike there: a longer window would
lag behind the audio.

**Playback of recordings** goes through the same `Player`, meter and analysis as live audio. The
backend keeps 600 ms queued, skips gaps, and waits for more at the live edge. `State::playing` is
the live service, `State::replay` the recorded one; only one of them is set.

**Reconnecting** only after data was received on that connection: an address that never worked is
more likely wrong. Attempts are 5 s apart, and the service continues to play.

**Scan in the backend thread.** The logic of `ensemble-directory`, copied for now. Events of
`dablib` go to one global bus, so a `DabSource` in another thread would mix the scanned ensembles
into the connected one. The scan tasks therefore only receive; the backend decodes their packets
and takes the events off the bus right away. 8 connections at a time, 5 s to connect, 10 s to
receive all labels. Ensembles that a later scan does not find are kept and marked.

**SPI objects** are listed from the directory of the carousel (`SpiEvent::Directory`, added to `dablib` for
this), so what is missing is known, and the schedule can say that a carousel has none. Bodies stay in
memory until the directory no longer lists them. SI and PI are shown as JSON of the decoded data, like in the
web UI, not as XML: what the decoder ignores is only visible in the hex dump. The directory also lists
objects whose type does not match their content, which the decoder accepts. Schedules are only tested with
synthetic data, as no source with PI was available.

**Independent of ediscope.** `ref/ediscope` (based on DABlin) has a similar scope. Only its
features are a reference, not its code: both implementations are to be compared with each other.

**Receive rate.** `DabStats::rx_rate` in `dablib` is always 0, so the GUI calculates it.

**Margin.** Time from the arrival of a frame to its transmission (ATST). Shown is the lowest one of the last
5 s, as the latest late frame counts, not the average. The first 5 s of a connection are left out because
of the burst of older frames. It depends on the clock of the computer, which is easily some 10 ms off, so a
negative margin is not marked as an error.

**Numbers that change** have digits of equal width and fixed places in the status line, so that nothing
moves. egui has no OpenType features, therefore the tabular digits (`tnum`) of Figtree are a font of their
own, made by `devsupport/fonts/tabular.py` and used before Figtree in regular weight. Names and titles keep
the normal digits.

**Programme type.** Names are those of TS 101 756 table 12. The table for North America is not supported.
Data services have none, as the code applies to the audio components only (EN 300 401, 8.1.5).

**Packages.** One disk image for both architectures of macOS, joined with `lipo`: nobody has to choose, and no
Intel computer is needed to build it. Made with the tools of Apple only, by the same script locally and on
GitHub. The bundle identifier `ch.digris.edinburgh` must not change after the first release.

**Updates.** The releases on GitHub are the only source, no server or manifest of our own. The thread of the
updater is separate from the backend, as the HTTP client (`ureq`) blocks. Nothing is installed without a click,
because a restart interrupts listening and deletes recordings. On macOS the new app is copied beside the old one,
has to be notarized and signed with our Team ID, and has to start and report the expected version, before both are
swapped by renaming. A shell waits for the end of the old one, which saves the settings, and opens the new one.
Linux and Windows only get a link: their packages are not signed. A build for the App Store has to leave this out.

**Licence.** GPL because of FAAD2. "Or later", as `winit` and `cpal` are Apache-2.0 only, which is compatible with
version 3 but not with version 2. For the App Store, whose terms do not go together with the GPL, FAAD2 would
have to be replaced.

## Features compared to CLI and web UI

| Feature | CLI | Web | GUI |
| --- | --- | --- | --- |
| EDI/TCP | yes | via forwarder | yes |
| Ensemble, service table | yes | yes | yes |
| Playback, level meter | yes | yes | yes |
| Volume | | yes | yes |
| DL, DL+, SLS | yes | yes | yes |
| SLS progress, PAD usage | | yes | yes |
| SPI status, SI, PI, logos | status, log | yes | yes |
| SPI object content | dump | yes | yes |
| SPI objects not received yet | | | yes |
| Logo cache | | yes | yes |
| Programme type, EDI and FIB errors, EDI margin | | | yes |
| PAD faults, announcements, EWS, FIG repetition | | | yes |
| DL and SLS history | | | yes |
| Loudness, spectrum | | | yes |
| Recorder, multitrack view | | | yes |
| JACK output | yes | | yes |
| Ensemble directory | | via HTTP | own scan |
| Air receiver: status, tune, scan | | yes | |
| SPI dump to a directory | yes | | |

## Open

- Missing features from the table above. The air receiver can use the HTTP client of the updates.
- Recorder: export of a selection, level statistics per service.
- Loss of the audio device while playing, selection of the output device.
- Packages: signature for Windows, icon (a placeholder, see `devsupport/icon/icon.py`), App Store.
- `core/src/audio.rs` and the event handling overlap with the CLI and could move to a common crate.
