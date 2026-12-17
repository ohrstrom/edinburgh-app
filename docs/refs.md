# References

## Repositories

Clones in `ref/`, which git ignores. Read only, and no code is copied, see [AGENTS.md](../AGENTS.md).

| Directory | Repository | Licence | For |
| --- | --- | --- | --- |
| `edinburgh` | `Opendigitalradio/edinburgh`, branch `next` | GPL-2.0 | source of `dablib`, CLI and web UI. Changes are not made in this clone |
| `craft-launcher` | `storytold/craft-launcher` | MIT or Apache-2.0 | look: top bar, search, fonts, borders (egui) |
| `ediscope` | `YoannQueret/ediscope` | GPL-3.0, based on DABlin | list of features only, see [AGENTS.md](../AGENTS.md) |
| `ls-stream-recorder` | `digris/ls-stream-recorder` | none found | idea of the multitrack recorder |
| `meters.lv2` | `x42/meters.lv2` | GPL-2.0 | level meters: concepts, ballistics, scales |
| `playout-rs` | a copy, not a clone | MIT | look and scale of the level meter (`web-ui/components/engine/level-meter.tsx`) |
| `rtrack` | `shakfu/rtrack` | GPL-3.0 | structure of an egui app with a separate core |

```shell
scripts/refs.sh pull   # update all clones
scripts/refs.sh link   # in a worktree: link ref/ and docs/local/ of the main checkout
```

## Standards

ETSI documents in `docs/local/ETSI`, most also as text for searching. They are not in git:
in a worktree, `scripts/refs.sh link` makes them available.

| Document | About |
| --- | --- |
| EN 300 401 | DAB system: FIC, FIGs, PAD |
| EN 301 234 | MOT |
| TR 101 496-2 | guidelines for the system features |
| TS 101 499 | slideshow (SLS) |
| TS 101 756 | registered tables |
| TS 102 371 | SPI, binary encoding and transport |
| TS 102 563 | DAB+ audio |
| TS 102 693 | EDI |
| TS 102 818 | SPI, XML |
| TS 102 821 | DCP: AF packets, PFT |
| TS 102 980 | DL+ |
| TS 103 176 | service linking and frequency information |
