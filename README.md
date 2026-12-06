# FTB Ultimine for NCLR

Port of [FTB Ultimine](https://github.com/FTBTeam/FTB-Ultimine) to the Horizon mod API, built for the pinned 6-patch SDK (`69ab572` + patches 0001-0006).

- Mod id: `ultimine`
- Version: `0.1.1`
- License: `LGPL-3.0-only` — the upstream license file is included verbatim in this repository.
- Credits: Original FTB Ultimine by FTB Team; ported to Horizon.

Chain mining with configurable limit, radius, shape (vein/sphere/column) and ore-tag matching, configured in serverconfig/ultimine-server.toml. Each block breaks through the player so drops, wear and statistics stay the game's. A port of FTB Team's Ultimine to the Horizon mod API.

> Upstream is published as **All Rights Reserved**. This repository is private and keeps the upstream `LICENSE.md` verbatim; do not redistribute without the original author's permission.

## Build

Place this directory at `sdk-tree/mods/ultimine/` in a Horizon SDK checkout, then:

```sh
cargo-horizon-mod build --wasm
```

The relative path dependency in `Cargo.toml` expects the SDK's `crates/horizon-mod-api`.
