# Airwave

Airwave is an ATC sim-game that allows you to control aircraft with your voice. It maintains the real-time strategy aspect of ATC, whilst making it more approachable for less seasoned players. Built to support multiplayer from the ground up.

![in-game screenshot](./banner.png)

## Status

Airwave is no longer under active development by me (thedevbird; `vandesm14` on GitHub). However, I've made this open-source to welcome contributions by the community. I'm happy to merge PRs and answer any questions (@ me in an issue, in the [Discord server](https://arwv.cc/discord), or via email at [contact@airwavegame.com](mailto:contact@airwavegame.com)). That said, I'm not in a position to make any code contributions myself.

Find out more info on the move to open-source and how we're moving forward here: https://blog.airwavegame.com/airwave-is-open-source-where-we-go-from-here.

### History

This repo starts at release `2026.10.02`. Development before that happened in a private repo, and I've squashed the history before publishing so nothing private could slip through an old commit. If anyone needs the source for an older version, I can put an archive somewhere if need be.

Thanks to Leon for his contributions to the early versions, which aren't in this history.

## Building from source

Requires [Rust](https://rust-lang.org/) and [mold](https://github.com/rui314/mold) (if on Linux). And optionally [just](https://just.systems/) + [mprocs](https://github.com/TerminalFi/mprocs) for build utils).

**1. Download the repo:**

```bash
git clone https://github.com/airwavegame/airwave
cd airwave
```

**2. Install VOSK model and libraries for voice integration:**

Even if you don't plan to use voice mode, our build step requires that VOSK libraries are downloaded. It's not great, feel free to make a PR if you're a wizard and can provide the right incantations to the `client/build.rs`.

```bash
# Using `just` (https://just.systems)
just fetch-assets

# Or run the commands in the `fetch-assets` recipe of the justfile if you don't have `just` installed
```

**3. Build all source code:**

```bash
# Debug builds
cargo dbuild

# Release builds
cargo dbuild --release
```

**4. Bake the map data:**

```bash
cargo drun --bin compile-maps
```

**5. Run Airwave:**

```bash
# Using the launcher (lets you run the client and server in different modes)
cargo drun --bin airwave

# Using mprocs (has procs for the server, client, second client, and launcher)
mprocs

# Singleplayer: Using the bins directly
cargo drun --bin airwave_server
cargo drun --bin airwave_client
```

## Contribution and Community

Contributions (of any kind) are welcome! Here's how you can help:

- **Report bugs or suggest features:** Open an [issue](https://arwv.cc/github/issues).
- **Contribute to the code:** Open a [pull request](https://arwv.cc/github/pulls).
- **Join the Discussion:** Contact us on [Discord](https://arwv.cc/discord).

## License

Airwave is licensed under the [GNU AGPLv3 license](./LICENSE).

Copyright (C) 2025 the Airwave contributors
