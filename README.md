# Signal for COSMIC

A Signal messaging client for the [COSMIC desktop environment][cosmic], built with [libcosmic][libcosmic] and [presage][presage].

Text messaging only -- no calls or video.

## Build Dependencies

- Rust (via [rustup][rustup])
- [protobuf compiler][protoc] (`protoc`) -- required by libsignal at build time
- [just][just] command runner

On Debian/Ubuntu:

```sh
apt-get install protobuf-compiler
```

Or download a binary from the [protobuf releases][protoc] and set `PROTOC=/path/to/protoc`.

## Building & Running

A [justfile](./justfile) is included for the [casey/just][just] command runner.

```sh
just run            # build and run (release profile)
just build-debug    # build with debug profile
just install        # install to system
just check          # run clippy
```

If `protoc` is not on your PATH, prefix commands with the env var:

```sh
PROTOC=/path/to/protoc just run
```

## How It Works

The app links to your existing Signal account as a **secondary device** (like Signal Desktop). On first launch you'll see a QR code -- scan it with Signal on your phone under Settings > Linked Devices.

### Architecture

```
COSMIC UI (iced/libcosmic)     Signal Worker (dedicated thread)
  ┌─────────────────┐           ┌──────────────────────┐
  │  AppModel        │  mpsc    │  presage Manager     │
  │  + views         │ ◄──────► │  + SqliteStore       │
  │  + subscriptions │          │  + receive_messages() │
  └─────────────────┘           └──────────────────────┘
```

- **UI thread**: COSMIC's Elm-style update loop (model + message + view)
- **Signal thread**: dedicated OS thread with single-threaded tokio runtime (presage futures are not `Send`)
- **Communication**: `tokio::sync::mpsc` channels in both directions
- **Storage**: SQLite via presage-store-sqlite at `~/.local/share/signal-for-cosmic/signal.db`

## Translators

[Fluent][fluent] is used for localization. Translation files are in [i18n/](./i18n). Copy [i18n/en](./i18n/en) to a new [ISO 639-1][iso-codes] directory and translate the `.ftl` file.

## Packaging

Vendor dependencies and build with vendored sources:

```sh
just vendor
just build-vendored
just rootdir=debian/signal-for-cosmic prefix=/usr install
```

## Developers

Install [rustup][rustup] and configure your editor for [rust-analyzer][rust-analyzer]. The [mold][mold] linker and [sccache][sccache] help with compile times.

The [whisperfish](./whisperfish) submodule is included as a reference for presage/libsignal-service integration patterns.

[cosmic]: https://github.com/pop-os/cosmic-epoch
[libcosmic]: https://github.com/pop-os/libcosmic
[presage]: https://github.com/whisperfish/presage
[protoc]: https://github.com/protocolbuffers/protobuf/releases
[fluent]: https://projectfluent.org/
[iso-codes]: https://en.wikipedia.org/wiki/List_of_ISO_639-1_codes
[just]: https://github.com/casey/just
[rustup]: https://rustup.rs/
[rust-analyzer]: https://rust-analyzer.github.io/
[mold]: https://github.com/rui314/mold
[sccache]: https://github.com/mozilla/sccache
