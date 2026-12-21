# Leafish native core for Trailcraft

This branch adds an independent Rust library for Minecraft Java Edition 1.20.1, protocol 763. The original Leafish desktop executable retains its legacy version table. Use the manifest in this folder for the new client core.

The core reuses Leafish's packed bit arrays, axis and direction definitions, and texture atlas allocator. It adapts the original block storage to a compact generic material type. Valence handles packet framing. The new decoder reads overworld chunks from Y -64 to 319, crops to the requested vertical range, and handles unloads and single or batched block edits. The consuming game supplies the block mapping, authentication, renderer, and survival rules.

Run these commands from the repository root with stable Rust.

```sh
cargo test --release --locked --manifest-path native/Cargo.toml
cargo run --release --locked --manifest-path native/Cargo.toml --example status -- 127.0.0.1:25565
```

The example queries the selected server's advertised protocol. It does not log in or download game assets. Protocol compatibility alone does not indicate support for the game's custom survival channels or Java mods.
