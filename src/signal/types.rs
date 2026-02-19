// SPDX-License-Identifier: MPL-2.0

use chrono::NaiveDateTime;

/// Identifier for a conversation thread, decoupled from presage internals.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ThreadId {
    Contact(uuid::Uuid),
    Group([u8; 32]),
}

impl std::fmt::Display for ThreadId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThreadId::Contact(uuid) => write!(f, "Contact({uuid})"),
            ThreadId::Group(key) => {
                write!(f, "Group(")?;
                for byte in &key[..4] {
                    write!(f, "{byte:02x}")?;
                }
                write!(f, "...)")
            }
        }
    }
}

/// Commands sent from the UI to the signal background worker.
#[derive(Debug)]
pub enum UiToWorker {
    /// Start the device linking flow (secondary device via QR code).
    LinkDevice,
    /// Send a text message to a thread.
    SendMessage { thread: ThreadId, body: String },
    /// Request the list of conversations.
    RequestConversations,
    /// Request messages for a specific thread.
    RequestMessages { thread: ThreadId },
}

/// Events sent from the signal background worker to the UI.
#[derive(Debug, Clone)]
pub enum WorkerToUi {
    /// The provisioning URL for QR code display during linking.
    LinkingUrl(String),
    /// Device linking completed successfully.
    Registered,
    /// Device linking failed with an error message.
    LinkingFailed(String),
    /// The manager is already registered (on startup).
    AlreadyRegistered,
    /// No registration found — show the link device UI.
    NotRegistered,
    /// A new message was received.
    MessageReceived(DisplayMessage),
    /// Response to RequestConversations.
    ConversationsList(Vec<ConversationSummary>),
    /// Response to RequestMessages.
    MessagesList {
        thread: ThreadId,
        messages: Vec<DisplayMessage>,
    },
    /// Contacts sync completed — reload conversations.
    ContactsSynced,
    /// Initial message queue drained — good time to refresh UI.
    QueueEmpty,
    /// An error occurred in the background worker.
    Error(String),
}

/// A message formatted for display in the UI.
#[derive(Debug, Clone)]
pub struct DisplayMessage {
    pub thread: ThreadId,
    pub sender_name: String,
    pub body: String,
    pub timestamp: NaiveDateTime,
    pub is_outgoing: bool,
}

/// Summary of a conversation for the conversation list.
#[derive(Debug, Clone)]
pub struct ConversationSummary {
    pub thread: ThreadId,
    pub title: String,
    pub last_message: Option<String>,
    pub last_timestamp: Option<NaiveDateTime>,
}
