# Repository Guidelines

EDInburgh App: desktop application (egui / eframe) for introspecting and playing DAB+ ensembles from EDI.

Read [docs/implementation.md](docs/implementation.md) first: state, plan and what to know before continuing.
[docs/design.md](docs/design.md) has the structure and the reasons for decisions, [docs/usage.md](docs/usage.md)
the usage, [docs/release.md](docs/release.md) versions and packages. Keep them up to date with the code.

## Structure
- `core/` (`edinburgh-app-core`): backend, state, audio, analysis. No UI toolkit.
- `src/`: the egui interface, one file per panel in `src/ui/`.
- `devsupport/render/`: pictures of the UI without a window.
- `ref/`: clones for reference, not in git. Read only. [docs/refs.md](docs/refs.md) lists them and the ETSI
  standards.
- `dablib`: the decoder, a crate of https://github.com/Opendigitalradio/edinburgh.

## Rules
- Git: the maintainer does all git write operations (commit, branch, push, …) and pull requests. Only edit
  the working tree.
- Code from `ref/` is not copied. `ref/ediscope` is special: use it only to see which features exist, do
  not read its decoder sources or `doc/fig-analysis.md`. Both tools are to be compared, so they have to be
  independent. Work from the ETSI standards.
- Decoder changes belong in the EDInburgh repository, and must not break its CLI, web UI and bindings.
  Building the ASC in `dablib/src/dab/msc.rs` is left to the maintainer.
- Simple before abstract. Duplicating something small from EDInburgh is fine, it can be untangled later.

## Checks
```shell
make verify    # format, clippy and tests
```
For visible changes also look at the result: `make render` (dark, light, narrow window).

## Style
- Tests are beside the code and named by behavior. Tests that need the global event bus or logger are in
  `core/tests/`, one process each.
- Short comments for reasons and units, not for what the code says.
- Commit subjects: short, imperative, with a type prefix (`feat:`, `fix:`, `refactor:`, `docs:`, `ci:`).
