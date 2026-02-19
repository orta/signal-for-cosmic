// SPDX-License-Identifier: MPL-2.0

use std::path::PathBuf;

use futures_util::StreamExt;
use presage::libsignal_service::configuration::SignalServers;
use presage::libsignal_service::proto::DataMessage;
use presage::manager::Registered;
use presage::model::identity::OnNewIdentity;
use presage::store::{ContentsStore, Thread};
use presage::Manager;
use presage_store_sqlite::SqliteStore;
use tokio::sync::mpsc;
use tracing::{error, info, warn};

use crate::signal::types::*;

/// Database filename inside the app data directory.
const DB_FILENAME: &str = "signal.db";

/// Device name shown in Signal's linked devices list.
const DEVICE_NAME: &str = "Signal for COSMIC";

/// Returns the path to the SQLite database file.
fn db_path() -> PathBuf {
    let data_dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("signal-for-cosmic");
    std::fs::create_dir_all(&data_dir).ok();
    data_dir.join(DB_FILENAME)
}

/// Open the presage SQLite store.
async fn open_store() -> anyhow::Result<SqliteStore> {
    let path = db_path();
    let db_str = path.display().to_string();
    info!("opening signal store at {db_str}");
    SqliteStore::open_with_passphrase(&db_str, None, OnNewIdentity::Trust)
        .await
        .map_err(|e| anyhow::anyhow!("failed to open signal store: {e}"))
}

/// Spawn the signal worker on a dedicated OS thread with its own single-threaded
/// tokio runtime. This is required because presage's futures are not `Send`.
pub fn spawn(
    ui_tx: mpsc::Sender<WorkerToUi>,
    ui_rx: mpsc::Receiver<UiToWorker>,
) {
    std::thread::Builder::new()
        .name("signal-worker".into())
        .stack_size(16 * 1024 * 1024) // 16 MiB — libsignal crypto needs deep stack space
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to create signal worker runtime");

            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, run(ui_tx, ui_rx));
        })
        .expect("failed to spawn signal worker thread");
}

/// The main background worker loop.
async fn run(
    ui_tx: mpsc::Sender<WorkerToUi>,
    ui_rx: mpsc::Receiver<UiToWorker>,
) {
    let store = match open_store().await {
        Ok(s) => s,
        Err(e) => {
            let _ = ui_tx
                .send(WorkerToUi::Error(format!("Failed to open store: {e}")))
                .await;
            return;
        }
    };

    // Try to load an existing registered manager.
    match Manager::load_registered(store.clone()).await {
        Ok(manager) => {
            info!("loaded existing registered manager");
            let _ = ui_tx.send(WorkerToUi::AlreadyRegistered).await;
            run_registered(manager, ui_tx, ui_rx).await;
        }
        Err(e) => {
            info!("no existing registration: {e}");
            let _ = ui_tx.send(WorkerToUi::NotRegistered).await;
            run_unlinked(store, ui_tx, ui_rx).await;
        }
    }
}

/// Run the worker in unlinked state, waiting for a LinkDevice command.
async fn run_unlinked(
    store: SqliteStore,
    ui_tx: mpsc::Sender<WorkerToUi>,
    mut ui_rx: mpsc::Receiver<UiToWorker>,
) {
    while let Some(cmd) = ui_rx.recv().await {
        match cmd {
            UiToWorker::LinkDevice => {
                info!("starting device linking");
                let (provisioning_tx, provisioning_rx) =
                    futures_channel::oneshot::channel::<url::Url>();

                // Run the linking and URL retrieval concurrently using spawn_local.
                // The provisioning URL is sent partway through the linking process.
                let ui_tx_url = ui_tx.clone();
                tokio::task::spawn_local(async move {
                    if let Ok(url) = provisioning_rx.await {
                        info!("got provisioning URL");
                        let _ = ui_tx_url
                            .send(WorkerToUi::LinkingUrl(url.to_string()))
                            .await;
                    }
                });

                // Await the linking process (this runs to completion).
                match Manager::link_secondary_device(
                    store.clone(),
                    SignalServers::Production,
                    DEVICE_NAME.to_string(),
                    provisioning_tx,
                )
                .await
                {
                    Ok(manager) => {
                        info!("device linked successfully");
                        let _ = ui_tx.send(WorkerToUi::Registered).await;
                        run_registered(manager, ui_tx, ui_rx).await;
                        return;
                    }
                    Err(e) => {
                        error!("linking failed: {e}");
                        let _ = ui_tx
                            .send(WorkerToUi::LinkingFailed(format!("Linking failed: {e}")))
                            .await;
                    }
                }
            }
            _ => {
                warn!("ignoring command in unlinked state: {cmd:?}");
            }
        }
    }
}

/// Run the worker in registered state: receive messages and handle commands.
async fn run_registered(
    mut manager: Manager<SqliteStore, Registered>,
    ui_tx: mpsc::Sender<WorkerToUi>,
    mut ui_rx: mpsc::Receiver<UiToWorker>,
) {
    // Start the message receiving stream.
    let mut messages_stream = match manager.receive_messages().await {
        Ok(stream) => Box::pin(stream),
        Err(e) => {
            error!("failed to start receiving messages: {e}");
            let _ = ui_tx
                .send(WorkerToUi::Error(format!(
                    "Failed to receive messages: {e}"
                )))
                .await;
            return;
        }
    };

    // Request contacts sync from the primary device. This call blocks
    // indefinitely (it waits for the response via the message stream, which
    // we aren't polling yet), so we use a short timeout — just enough to
    // send the request. The actual response arrives via the message stream
    // and gets handled in the select loop below.
    match tokio::time::timeout(
        std::time::Duration::from_secs(5),
        manager.request_contacts(),
    )
    .await
    {
        Ok(Ok(())) => info!("contacts sync request completed"),
        Ok(Err(e)) => warn!("contacts sync request failed: {e}"),
        Err(_) => info!("contacts sync request sent (timed out waiting for response)"),
    }

    loop {
        tokio::select! {
            // Handle incoming Signal messages.
            received = messages_stream.next() => {
                match received {
                    Some(presage::model::messages::Received::Content(content)) => {
                        if let Some(mut msg) = content_to_display_message(&content) {
                            if !msg.is_outgoing {
                                msg.sender_name = resolve_sender_name(manager.store(), &msg.sender_name).await;
                            }
                            let _ = ui_tx.send(WorkerToUi::MessageReceived(msg)).await;
                        }
                    }
                    Some(presage::model::messages::Received::QueueEmpty) => {
                        info!("message queue empty (initial sync complete)");
                        let _ = ui_tx.send(WorkerToUi::QueueEmpty).await;
                    }
                    Some(presage::model::messages::Received::Contacts) => {
                        info!("contacts sync received");
                        let _ = ui_tx.send(WorkerToUi::ContactsSynced).await;
                    }
                    None => {
                        warn!("message stream ended");
                        break;
                    }
                }
            }

            // Handle commands from the UI.
            cmd = ui_rx.recv() => {
                match cmd {
                    Some(UiToWorker::SendMessage { thread, body }) => {
                        send_message(&mut manager, &thread, &body, &ui_tx).await;
                    }
                    Some(UiToWorker::RequestConversations) => {
                        let convos = load_conversations(&manager).await;
                        let _ = ui_tx.send(WorkerToUi::ConversationsList(convos)).await;
                    }
                    Some(UiToWorker::RequestMessages { thread }) => {
                        let messages = load_messages(&manager, &thread).await;
                        let _ = ui_tx.send(WorkerToUi::MessagesList { thread, messages }).await;
                    }
                    Some(UiToWorker::LinkDevice) => {
                        warn!("ignoring LinkDevice command: already registered");
                    }
                    None => {
                        info!("UI channel closed, shutting down worker");
                        break;
                    }
                }
            }
        }
    }
}

/// Convert a presage Content into a DisplayMessage, if it contains text.
fn content_to_display_message(
    content: &presage::libsignal_service::prelude::Content,
) -> Option<DisplayMessage> {
    use presage::libsignal_service::content::ContentBody;

    let thread = thread_from_content(content);

    match &content.body {
        ContentBody::DataMessage(data_msg) => {
            let body = data_msg.body.as_deref().unwrap_or("").to_string();
            if body.is_empty() {
                return None;
            }

            let timestamp =
                chrono::DateTime::from_timestamp_millis(content.metadata.timestamp as i64)
                    .map(|dt| dt.naive_utc())
                    .unwrap_or_default();

            let sender_name = content.metadata.sender.raw_uuid().to_string();

            Some(DisplayMessage {
                thread,
                sender_name,
                body,
                timestamp,
                is_outgoing: false,
            })
        }
        ContentBody::SynchronizeMessage(sync) => {
            let sent = sync.sent.as_ref()?;
            let data_msg = sent.message.as_ref()?;
            let body = data_msg.body.as_deref().unwrap_or("").to_string();
            if body.is_empty() {
                return None;
            }

            let timestamp = chrono::DateTime::from_timestamp_millis(
                sent.timestamp.unwrap_or(content.metadata.timestamp) as i64,
            )
            .map(|dt| dt.naive_utc())
            .unwrap_or_default();

            // For sync messages, figure out the thread from the destination.
            let thread = if let Some(ref group_context) = data_msg.group_v2 {
                if let Ok(key) = group_context
                    .master_key
                    .as_deref()
                    .unwrap_or_default()
                    .try_into()
                {
                    ThreadId::Group(key)
                } else {
                    thread
                }
            } else if let Some(ref dest_uuid) = sent.destination_service_id {
                if let Ok(uuid) = dest_uuid.parse() {
                    ThreadId::Contact(uuid)
                } else {
                    thread
                }
            } else {
                thread
            };

            Some(DisplayMessage {
                thread,
                sender_name: "You".to_string(),
                body,
                timestamp,
                is_outgoing: true,
            })
        }
        _ => None,
    }
}

/// Extract a ThreadId from presage Content.
fn thread_from_content(content: &presage::libsignal_service::prelude::Content) -> ThreadId {
    let thread = Thread::try_from(content);
    match thread {
        Ok(Thread::Contact(uuid)) => ThreadId::Contact(uuid),
        Ok(Thread::Group(key)) => ThreadId::Group(key),
        Err(_) => ThreadId::Contact(content.metadata.sender.raw_uuid()),
    }
}

/// Send a text message to a thread.
async fn send_message(
    manager: &mut Manager<SqliteStore, Registered>,
    thread: &ThreadId,
    body: &str,
    ui_tx: &mpsc::Sender<WorkerToUi>,
) {
    use presage::libsignal_service::protocol::ServiceId;
    use std::time::{SystemTime, UNIX_EPOCH};

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;

    let data_message = DataMessage {
        body: Some(body.to_string()),
        timestamp: Some(timestamp),
        ..Default::default()
    };

    let result = match thread {
        ThreadId::Contact(uuid) => {
            manager
                .send_message(ServiceId::Aci((*uuid).into()), data_message, timestamp)
                .await
        }
        ThreadId::Group(master_key) => {
            manager
                .send_message_to_group(master_key, data_message, timestamp)
                .await
        }
    };

    if let Err(e) = result {
        error!("failed to send message: {e}");
        let _ = ui_tx
            .send(WorkerToUi::Error(format!("Failed to send: {e}")))
            .await;
    }
}

/// Load the list of conversations from the store.
/// Only includes threads that have at least one message.
async fn load_conversations(
    manager: &Manager<SqliteStore, Registered>,
) -> Vec<ConversationSummary> {
    let store = manager.store();
    let mut summaries = Vec::new();

    // Load contact conversations.
    if let Ok(contacts) = store.contacts().await {
        for contact_result in contacts {
            let Ok(contact) = contact_result else {
                continue;
            };

            let (last_message, last_timestamp) =
                last_message_preview(store, &Thread::Contact(contact.uuid)).await;

            // Skip contacts with no messages.
            if last_timestamp.is_none() {
                continue;
            }

            let thread = ThreadId::Contact(contact.uuid);
            let title = resolve_contact_display_name(store, &contact).await;

            summaries.push(ConversationSummary {
                thread,
                title,
                last_message,
                last_timestamp,
            });
        }
    }

    // Load group conversations.
    if let Ok(groups) = store.groups().await {
        for group_result in groups {
            let Ok((master_key, group)) = group_result else {
                continue;
            };

            let (last_message, last_timestamp) =
                last_message_preview(store, &Thread::Group(master_key)).await;

            // Skip groups with no messages.
            if last_timestamp.is_none() {
                continue;
            }

            let thread = ThreadId::Group(master_key);
            let title = group.title.clone();

            summaries.push(ConversationSummary {
                thread,
                title,
                last_message,
                last_timestamp,
            });
        }
    }

    // Sort by most recent message timestamp (descending).
    summaries.sort_by(|a, b| b.last_timestamp.cmp(&a.last_timestamp));

    summaries
}

/// Resolve a sender UUID string to a display name.
/// Checks: contact name → cached profile name → phone number → UUID.
async fn resolve_sender_name(store: &SqliteStore, sender_uuid_str: &str) -> String {
    if let Ok(uuid) = sender_uuid_str.parse::<uuid::Uuid>() {
        if let Ok(Some(contact)) = store.contact_by_id(&uuid).await {
            return resolve_contact_display_name(store, &contact).await;
        }
    }
    sender_uuid_str.to_string()
}

/// Build a display name for a contact.
/// Checks: contact name → cached profile name → phone number → UUID.
async fn resolve_contact_display_name(
    store: &SqliteStore,
    contact: &presage::model::contacts::Contact,
) -> String {
    // 1. Use the synced contact name (from the primary device's address book).
    if !contact.name.is_empty() {
        return contact.name.clone();
    }

    // 2. Try the cached Signal profile name.
    if let Some(name) = profile_display_name(store, contact).await {
        return name;
    }

    // 3. Fall back to phone number or UUID.
    contact
        .phone_number
        .as_ref()
        .map(|p| p.to_string())
        .unwrap_or_else(|| contact.uuid.to_string())
}

/// Try to get a display name from a contact's cached profile.
async fn profile_display_name(
    store: &SqliteStore,
    contact: &presage::model::contacts::Contact,
) -> Option<String> {
    use presage::libsignal_service::prelude::ProfileKey;

    let key_bytes: [u8; 32] = contact.profile_key.as_slice().try_into().ok()?;
    let profile_key = ProfileKey::create(key_bytes);
    let profile = store.profile(contact.uuid, profile_key).await.ok()??;
    let profile_name = profile.name?;

    if let Some(family) = profile_name.family_name {
        Some(format!("{} {}", profile_name.given_name, family))
    } else {
        Some(profile_name.given_name)
    }
}

/// Get the last message preview and timestamp for a thread.
async fn last_message_preview(
    store: &SqliteStore,
    thread: &Thread,
) -> (Option<String>, Option<chrono::NaiveDateTime>) {
    match store.messages(thread, ..).await {
        Ok(msgs) => {
            let last = msgs.filter_map(|r| r.ok()).last();
            match last {
                Some(content) => {
                    let body = match &content.body {
                        presage::libsignal_service::content::ContentBody::DataMessage(dm) => {
                            dm.body.clone()
                        }
                        _ => None,
                    };
                    let ts = chrono::DateTime::from_timestamp_millis(
                        content.metadata.timestamp as i64,
                    )
                    .map(|dt| dt.naive_utc());
                    (body, ts)
                }
                None => (None, None),
            }
        }
        Err(_) => (None, None),
    }
}

/// Load messages for a specific thread.
async fn load_messages(
    manager: &Manager<SqliteStore, Registered>,
    thread_id: &ThreadId,
) -> Vec<DisplayMessage> {
    let store = manager.store();
    let thread = match thread_id {
        ThreadId::Contact(uuid) => Thread::Contact(*uuid),
        ThreadId::Group(key) => Thread::Group(*key),
    };

    let mut messages: Vec<DisplayMessage> = match store.messages(&thread, ..).await {
        Ok(contents) => contents
            .filter_map(|r| r.ok())
            .filter_map(|content| content_to_display_message(&content))
            .collect(),
        Err(e) => {
            error!("failed to load messages for {thread_id}: {e}");
            return Vec::new();
        }
    };

    // Resolve sender names from contacts.
    for msg in &mut messages {
        if !msg.is_outgoing {
            msg.sender_name = resolve_sender_name(store, &msg.sender_name).await;
        }
    }

    messages
}
