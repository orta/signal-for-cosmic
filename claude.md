# Claude Code Context

## Project

Signal for COSMIC -- a text messaging Signal client for the COSMIC desktop environment. Built with libcosmic (iced-based Elm architecture) and presage (high-level Signal protocol library). Secondary device only (links via QR code scan from phone). No calls or video.

- **License:** MPL-2.0
- **APP_ID:** `com.github.orta.SignalForCosmic`
- **Rust edition:** 2024

## Build

Requires `protoc` (protobuf compiler) on PATH or set `PROTOC=/path/to/protoc`. Uses [just](https://github.com/casey/just) as the command runner.

```sh
just run          # build and run (release)
just build-debug  # debug build
just check        # clippy
```

## Architecture

Two threads communicate via `tokio::sync::mpsc` channels:

1. **UI thread** -- COSMIC's Elm-style loop (`AppModel` + `Message` + `update` + `view`)
2. **Signal worker thread** -- dedicated OS thread with single-threaded tokio runtime + `LocalSet`

The worker thread is necessary because **presage futures are not `Send`** (libsignal-protocol uses `dyn Future` without Send bounds). The worker owns the presage `Manager` and `SqliteStore`.

### Channel Protocol

- `UiToWorker` -- commands from UI to worker (LinkDevice, SendMessage, RequestConversations, RequestMessages)
- `WorkerToUi` -- events from worker to UI (LinkingUrl, Registered, MessageReceived, ConversationsList, etc.)
- A COSMIC `Subscription` polls the `WorkerToUi` receiver and emits `Message::SignalEvent` variants

### App State Machine

```
Initializing -> Unlinked -> Linking (QR code) -> Registered (conversations)
                   ^                                  |
                   +---- on error --------------------+
```

## Module Layout

```
src/
  main.rs              -- entry point, tracing init
  app.rs               -- COSMIC Application impl, state machine, update/view dispatch
  config.rs            -- COSMIC config entry
  i18n.rs              -- Fluent localization setup
  signal/
    mod.rs             -- re-exports
    types.rs           -- ThreadId, UiToWorker, WorkerToUi, DisplayMessage, ConversationSummary
    worker.rs          -- background presage Manager, message receive loop, send, load conversations
  views/
    mod.rs             -- re-exports
    linking.rs         -- QR code linking views (unlinked, linking, failed)
    conversation_list.rs -- sidebar conversation list
    conversation.rs    -- message bubbles + compose bar
```

## Key Patterns

- **Optimistic send:** when the user sends a message, it's immediately added to the local message list before the worker confirms delivery.
- **QR provisioning:** `Manager::link_secondary_device()` uses a `futures_channel::oneshot::Sender<url::Url>` to deliver the provisioning URL partway through linking. A `spawn_local` task awaits the URL and forwards it to the UI.
- **Thread identity:** `ThreadId` is a local enum (`Contact(Uuid)` | `Group([u8; 32])`) decoupled from presage's `Thread` type, so UI code doesn't depend on presage internals.
- **Conversation list refreshes** on every incoming message to keep previews current.

## Important Caveats

- **curve25519-dalek patch:** presage's workspace patches `curve25519-dalek` to Signal's fork. This must be replicated in `[patch.crates-io]` in our `Cargo.toml` or the build fails with version conflicts.
- **sqlx runtime feature:** presage-store-sqlite uses sqlx internally but its workspace-level `runtime-tokio` feature doesn't propagate to consumers. We add `sqlx = { version = "0.8", features = ["runtime-tokio"] }` as a direct dependency.
- **presage version pinning:** both `presage` and `presage-store-sqlite` must use the same git rev. Currently pinned to `907254d` (main branch, post-0.7.0) because the 0.7.0 tag has protobuf compatibility issues with the current Signal protocol.
- **Non-Send futures:** any new async work touching presage must run inside the worker thread's `LocalSet`. Use `tokio::task::spawn_local`, not `tokio::spawn`.
- **Worker thread stack size:** set to 16 MiB. libsignal's crypto operations (especially during device linking) need more stack space than the default 8 MiB.
- **SQLite store opening:** use `SqliteStore::open_with_passphrase(path, None, ...)` — not `open()`. The `open_with_passphrase` variant calls `create_if_missing(true)` and accepts a plain file path (no `sqlite://` prefix).
- **SQLite store path:** `~/.local/share/signal-for-cosmic/signal.db`
- **Contacts sync:** `manager.request_contacts()` deadlocks inside the worker's `tokio::select!` loop because the function internally waits for the message stream (which can't be polled while the select handler is blocked). It must be called **before** entering the select loop. Currently called with a 5-second timeout after `receive_messages()` starts; the actual contact data arrives later via `Received::Contacts` in the message stream.
- **No message history sync:** Signal does not sync message history to secondary devices. Only messages sent/received after linking are available.

## Localization

Fluent `.ftl` files in `i18n/en/signal_for_cosmic.ftl`. Use the `fl!()` macro for all user-facing strings.
