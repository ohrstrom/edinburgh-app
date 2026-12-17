# Implementation: state and plan

As of 2026-12-17, when the code moved here from `gui/` of the EDInburgh repository (branch `feat/gui`).

## The decoder

`dablib` comes from the branch `next` of EDInburgh, `Cargo.lock` has the exact commit. After changes there
are pushed: `cargo update -p dablib`, then the checks. To try changes before that, add this to `Cargo.toml`
for the time being, and do not commit it:

```toml
[patch."https://github.com/Opendigitalradio/edinburgh"]
dablib = { path = "../../odr/edinburgh/dablib" }
```

## Done

| Part | State |
| --- | --- |
| Connection | EDI/TCP, saved and starred connections, reconnect, connect on start, EDI and FIB errors, margin |
| Top bar | pages Receiver, Directory, Recorder, Log; search (Cmd / Ctrl + K); title bar on macOS |
| Service | DL, DL+, SLS, PAD usage and faults, history of labels (by day) and slides |
| Ensemble | CU bar with gaps and conflicts, tiles, table with PTY |
| Audio | meter with peak hold, EBU R128, true peak, correlation, spectrum, spectrogram |
| Signalling | announcements: running ones, support by service; EWS alerts; repetition of the FIGs, load of the FIC |
| Recorder | all services for an hour, waveforms, labels and slides, silences, playback |
| Directory | scan of hosts and port ranges on request, tiles and table of every ensemble found |
| SPI | services with logos and bearers, schedule, objects with checks, image / text / hex |
| Updates | version in the status line, check of the releases on GitHub, installation on macOS |
| Log | messages of the app and of `dablib`, by level |

Not tested so far:

- SPI schedule with real data. No source with PI is known, only synthetic schedules were used.
- Recording for a full hour, real silences, gaps and conflicts in the CU bar.
- Running announcements, EWS alerts and PAD faults on air. Only synthetic ones were used, support is signalled on
  `edi-proxy-1` (8111 to 8114, 8118: traffic), participation in EWS on 8114, 8118, 8119 and 8120.
- An update from one published release to the next, with the restart. Its parts were tested.
- Linux, JACK.

## Next

In this order, each step complete with tests, pictures and docs. The scope of steps 2 to 6 comes from the
feature list of ediscope; the implementation is independent of it (see [AGENTS.md](../AGENTS.md)).

1. **Small things**, as they come up:
   - The window buttons of macOS are above the middle of the top bar (52 pt). A bar of about 44 pt would
     look centred. Proposed, not decided: `HEIGHT` in `src/ui/header.rs`.
   - Name of the settings and cache directories. It still is `edinburgh-gui` (`NAME` in `src/main.rs`,
     `core/src/backend.rs`), so that connections and history are kept. Renaming needs a migration.
2. **Decoder additions** in EDInburgh, as small as possible. FIB errors, PTY, timestamps, PAD conformance,
   announcements, EWS, repetition of the FIGs and service following are done.
3. **Signalling tab**: announcements, EWS and repetition of the FIGs are done. Next: service following
   (`Ensemble.following` of `dablib`, complete only after about 2 minutes), MNSC.
4. **Input**: EDI over UDP, PFT with FEC.
5. **Recorder**: export of a selection, level statistics per service.
6. **RadioDNS**: lookup for the services, SPI over IP. Sends requests to the outside, so only on request.

Later: the air receiver (status, tuning, scan), SPI dump to a directory, selection of
the output device and its loss while playing, final icon, signed packages for
Windows, App Store (needs another AAC decoder than FAAD2 and the sandbox).

## Live sources

| Address | What |
| --- | --- |
| `edi-proxy-ch-1.digris.net:8855` | EId 0x4401 "DIG D04 - ZH", 19 services, all 864 CUs. The only one used with SPI: SubCh 30, address 1, one SI and 60 logos, no PI. A complete carousel takes 5 to 9 minutes |
| `edi-proxy-ch-1.digris.net:8851-8866` | range for the scan |
| `edi-proxy-1.digris.net:8110-8125` | range for the scan, 9 ensembles from Germany, no SPI |
| `143.110.165.229:10001` / `:10002` | test multiplexes, Rust port of the mux / C++ fork |

Timestamps: absolute on `edi-proxy-ch-1` (frames arrive about 2 s ahead) and on the test multiplexes (10 to
50 ms late), only relative on `edi-proxy-1`.

Seen on 8855: a logo of "Positive", `87226607.png`, is announced as PNG but is a JPEG (shown in amber).
"GDS.FM" has a black logo with transparency, useful to check the dark theme. "Suisse Podcast" has no audio.

## Good to know

egui 0.38:

- Named font families panic until the fonts are installed, and `set_fonts` takes effect in the next frame.
  Tests call `theme::setup(&ctx)` before the first frame.
- `RichText::strong` only changes the color. Use `widgets::strong` for a heavier font.
- Widgets painted here need `widget_info` for screen readers. Tests also find them by that name.
- Use `ui.scope_id()`, not `ui.id()`. `RawInput` has no `modifiers`: they are in the events.
- A popup remembers its height from the last frame. A `ScrollArea` inside needs `min_scrolled_height`.
- Labels in clickable rows must not be selectable, they would take the clicks.
- `horizontal_wrapped` makes rows as high as a button. For text only, use `horizontal_top` with columns.
- egui_kittest advances 0.25 s per step: too slow for double clicks, unless the limit is raised.

Others:

- `dablib::dab::bus::init_event_bus` works once per process, hence one backend per process.
- `dablib` has no constructors for an ensemble or a schedule: `core/src/testing.rs` builds them from bytes.
- `core/tests/logs.rs` panics on purpose, the message in the output is not a failure.

## References

Repositories in `ref/` and the ETSI standards: see [refs.md](refs.md).

Not moved, and deleted: `gui-iced` (the same with iced) and the source of egui-shadcn (tried and dropped).
