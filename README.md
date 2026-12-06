# FTB Ultimine for NCLR

Port of [FTB Ultimine](https://github.com/FTBTeam/FTB-Ultimine) to the Horizon mod API, built for the pinned 6-patch SDK (`69ab572` + patches 0001-0006).

- Mod id: `ultimine`
- Version: `0.1.1`
- License: upstream **All Rights Reserved** — `LICENSE.md` is included verbatim. This repository is public for source visibility only; no open-source licence is granted.
- Credits: Original FTB Ultimine by FTB Team; ported to Horizon.

Chain mining with configurable limit, radius, shape (vein/sphere/column) and ore-tag matching, configured in serverconfig/ultimine-server.toml. Each block breaks through the player so drops, wear and statistics stay the game's. A port of FTB Team's Ultimine to the Horizon mod API.

> Upstream is published as **All Rights Reserved**. This repository was made public on request, but that does not grant any redistribution or reuse rights beyond the upstream licence.

## Build

Place this directory at `sdk-tree/mods/ultimine/` in a Horizon SDK checkout, then:

```sh
cargo-horizon-mod build --wasm
```

The relative path dependency in `Cargo.toml` expects the SDK's `crates/horizon-mod-api`.
