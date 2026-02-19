// SPDX-License-Identifier: MPL-2.0

use crate::config::Config;
use crate::fl;
use crate::signal::types::*;
use cosmic::app::context_drawer;
use cosmic::cosmic_config::{self, CosmicConfigEntry};
use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::{Length, Subscription};
use cosmic::widget::{self, about::About, menu};
use cosmic::{iced_futures, prelude::*};
use futures_util::SinkExt;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const APP_ICON: &[u8] = include_bytes!("../resources/icons/hicolor/scalable/apps/icon.svg");

/// The application state machine.
#[derive(Debug, Clone)]
pub enum AppState {
    /// Initial state while the worker starts up.
    Initializing,
    /// No device linked — show "Link Device" button.
    Unlinked,
    /// Device linking in progress — show QR code.
    Linking { qr_url: String },
    /// Linking failed — show error with retry button.
    LinkingFailed { error: String },
    /// Device registered and ready to use.
    Registered,
}

/// The application model stores app-specific state.
pub struct AppModel {
    core: cosmic::Core,
    context_page: ContextPage,
    about: About,
    key_binds: HashMap<menu::KeyBind, MenuAction>,
    config: Config,

    /// Current application state.
    app_state: AppState,
    /// Channel to send commands to the signal worker.
    worker_tx: Option<mpsc::Sender<UiToWorker>>,
    /// Channel to receive events from the signal worker (shared for subscription).
    worker_rx: Arc<Mutex<mpsc::Receiver<WorkerToUi>>>,

    /// List of conversations loaded from the store.
    conversations: Vec<ConversationSummary>,
    /// The currently selected conversation thread.
    active_thread: Option<ThreadId>,
    /// Messages in the active conversation.
    messages: Vec<DisplayMessage>,
    /// Text in the compose input.
    compose_text: String,
}

/// Messages emitted by the application and its widgets.
#[derive(Debug, Clone)]
pub enum Message {
    /// An event received from the signal background worker.
    SignalEvent(WorkerToUi),
    /// User clicked "Link Device".
    StartLinking,
    /// User clicked a conversation in the list.
    SelectConversation(ThreadId),
    /// User typed in the compose input.
    ComposeChanged(String),
    /// User pressed Send or Enter.
    SendMessage,

    LaunchUrl(String),
    ToggleContextPage(ContextPage),
    UpdateConfig(Config),
}

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "com.github.orta.SignalForCosmic";

    fn core(&self) -> &cosmic::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::Core {
        &mut self.core
    }

    fn init(
        core: cosmic::Core,
        _flags: Self::Flags,
    ) -> (Self, Task<cosmic::Action<Self::Message>>) {
        // Set up channels between UI and signal worker.
        let (ui_to_worker_tx, ui_to_worker_rx) = mpsc::channel::<UiToWorker>(32);
        let (worker_to_ui_tx, worker_to_ui_rx) = mpsc::channel::<WorkerToUi>(64);

        // Spawn the signal background worker on a dedicated thread
        // (presage futures are not Send, so they need a single-threaded runtime).
        crate::signal::worker::spawn(worker_to_ui_tx, ui_to_worker_rx);

        let about = About::default()
            .name(fl!("app-title"))
            .icon(widget::icon::from_svg_bytes(APP_ICON))
            .version(env!("CARGO_PKG_VERSION"))
            .links([(fl!("repository"), REPOSITORY)])
            .license(env!("CARGO_PKG_LICENSE"));

        let mut app = AppModel {
            core,
            context_page: ContextPage::default(),
            about,
            key_binds: HashMap::new(),
            config: cosmic_config::Config::new(Self::APP_ID, Config::VERSION)
                .map(|context| match Config::get_entry(&context) {
                    Ok(config) => config,
                    Err((_errors, config)) => config,
                })
                .unwrap_or_default(),
            app_state: AppState::Initializing,
            worker_tx: Some(ui_to_worker_tx),
            worker_rx: Arc::new(Mutex::new(worker_to_ui_rx)),
            conversations: Vec::new(),
            active_thread: None,
            messages: Vec::new(),
            compose_text: String::new(),
        };

        let command = app.update_title();
        (app, command)
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        let menu_bar = menu::bar(vec![menu::Tree::with_children(
            menu::root(fl!("view")).apply(Element::from),
            menu::items(
                &self.key_binds,
                vec![menu::Item::Button(fl!("about"), None, MenuAction::About)],
            ),
        )]);

        vec![menu_bar.into()]
    }

    /// No nav bar — we use a custom conversation list instead.
    fn nav_model(&self) -> Option<&widget::nav_bar::Model> {
        None
    }

    fn context_drawer(&self) -> Option<context_drawer::ContextDrawer<'_, Self::Message>> {
        if !self.core.window.show_context {
            return None;
        }

        Some(match self.context_page {
            ContextPage::About => context_drawer::about(
                &self.about,
                |url| Message::LaunchUrl(url.to_string()),
                Message::ToggleContextPage(ContextPage::About),
            ),
        })
    }

    fn view(&self) -> Element<'_, Self::Message> {
        match &self.app_state {
            AppState::Initializing => {
                widget::container(widget::text::body(fl!("initializing")))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .into()
            }

            AppState::Unlinked => {
                crate::views::linking::view_unlinked()
            }

            AppState::Linking { qr_url } => {
                crate::views::linking::view_linking(qr_url)
            }

            AppState::LinkingFailed { error } => {
                crate::views::linking::view_linking_failed(error)
            }

            AppState::Registered => self.view_registered(),
        }
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        let mut subscriptions = vec![
            // Watch for application configuration changes.
            self.core()
                .watch_config::<Config>(Self::APP_ID)
                .map(|update| Message::UpdateConfig(update.config)),
        ];

        // Signal worker event subscription.
        let rx = self.worker_rx.clone();
        subscriptions.push(Subscription::run_with_id(
            "signal-worker-events",
            iced_futures::stream::channel(64, move |mut emitter| {
                let rx = rx.clone();
                async move {
                    let mut rx = rx.lock().await;
                    while let Some(event) = rx.recv().await {
                        if emitter.send(Message::SignalEvent(event)).await.is_err() {
                            break;
                        }
                    }
                }
            }),
        ));

        Subscription::batch(subscriptions)
    }

    fn update(&mut self, message: Self::Message) -> Task<cosmic::Action<Self::Message>> {
        match message {
            Message::SignalEvent(event) => self.handle_signal_event(event),

            Message::StartLinking => {
                if let Some(tx) = &self.worker_tx {
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        let _ = tx.send(UiToWorker::LinkDevice).await;
                    });
                    self.app_state = AppState::Linking {
                        qr_url: String::new(),
                    };
                }
            }

            Message::SelectConversation(thread) => {
                self.active_thread = Some(thread.clone());
                // Request messages for the selected conversation.
                if let Some(tx) = &self.worker_tx {
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        let _ = tx.send(UiToWorker::RequestMessages { thread }).await;
                    });
                }
            }

            Message::ComposeChanged(text) => {
                self.compose_text = text;
            }

            Message::SendMessage => {
                let body = self.compose_text.trim().to_string();
                if !body.is_empty() {
                    if let (Some(thread), Some(tx)) = (&self.active_thread, &self.worker_tx) {
                        let thread = thread.clone();
                        let tx = tx.clone();
                        let body_clone = body.clone();
                        tokio::spawn(async move {
                            let _ = tx
                                .send(UiToWorker::SendMessage {
                                    thread,
                                    body: body_clone,
                                })
                                .await;
                        });

                        // Optimistically show the sent message in the UI.
                        if let Some(active) = &self.active_thread {
                            self.messages.push(DisplayMessage {
                                thread: active.clone(),
                                sender_name: "You".to_string(),
                                body,
                                timestamp: chrono::Utc::now().naive_utc(),
                                is_outgoing: true,
                            });
                        }
                        self.compose_text.clear();
                    }
                }
            }

            Message::ToggleContextPage(context_page) => {
                if self.context_page == context_page {
                    self.core.window.show_context = !self.core.window.show_context;
                } else {
                    self.context_page = context_page;
                    self.core.window.show_context = true;
                }
            }

            Message::UpdateConfig(config) => {
                self.config = config;
            }

            Message::LaunchUrl(url) => {
                if let Err(err) = open::that_detached(&url) {
                    eprintln!("failed to open {url:?}: {err}");
                }
            }
        }
        Task::none()
    }
}

impl AppModel {
    /// Handle events from the signal background worker.
    fn handle_signal_event(&mut self, event: WorkerToUi) {
        match event {
            WorkerToUi::AlreadyRegistered => {
                self.app_state = AppState::Registered;
                self.request_conversations();
            }

            WorkerToUi::NotRegistered => {
                self.app_state = AppState::Unlinked;
            }

            WorkerToUi::LinkingUrl(url) => {
                self.app_state = AppState::Linking { qr_url: url };
            }

            WorkerToUi::Registered => {
                self.app_state = AppState::Registered;
                self.request_conversations();
            }

            WorkerToUi::LinkingFailed(error) => {
                self.app_state = AppState::LinkingFailed { error };
            }

            WorkerToUi::MessageReceived(msg) => {
                // If this message is for the active conversation, add it to the view.
                if self.active_thread.as_ref() == Some(&msg.thread) {
                    self.messages.push(msg);
                }
                // Refresh the conversation list to update previews.
                self.request_conversations();
            }

            WorkerToUi::ConversationsList(convos) => {
                self.conversations = convos;
            }

            WorkerToUi::MessagesList { thread, messages } => {
                if self.active_thread.as_ref() == Some(&thread) {
                    self.messages = messages;
                }
            }

            WorkerToUi::ContactsSynced | WorkerToUi::QueueEmpty => {
                self.request_conversations();
            }

            WorkerToUi::Error(err) => {
                eprintln!("signal worker error: {err}");
            }
        }
    }

    /// Send a request to the worker to load conversations.
    fn request_conversations(&self) {
        if let Some(tx) = &self.worker_tx {
            let tx = tx.clone();
            tokio::spawn(async move {
                let _ = tx.send(UiToWorker::RequestConversations).await;
            });
        }
    }

    /// View for the registered (main messaging) state.
    fn view_registered(&self) -> Element<'_, Message> {
        let convo_list = crate::views::conversation_list::view_conversation_list(
            &self.conversations,
            self.active_thread.as_ref(),
        );

        let convo_view = if let Some(thread) = &self.active_thread {
            let title = self
                .conversations
                .iter()
                .find(|c| &c.thread == thread)
                .map(|c| c.title.as_str())
                .unwrap_or("Conversation");

            crate::views::conversation::view_conversation(
                &self.messages,
                &self.compose_text,
                title,
            )
        } else {
            crate::views::conversation::view_no_conversation()
        };

        // Split layout: conversation list on the left, conversation view on the right.
        let left = widget::container(convo_list)
            .width(280)
            .height(Length::Fill);

        let right = widget::container(convo_view)
            .width(Length::Fill)
            .height(Length::Fill);

        widget::row::with_capacity(2)
            .push(left)
            .push(right)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Updates the header and window titles.
    pub fn update_title(&mut self) -> Task<cosmic::Action<Message>> {
        let window_title = fl!("app-title");

        if let Some(id) = self.core.main_window_id() {
            self.set_window_title(window_title, id)
        } else {
            Task::none()
        }
    }
}

/// The context page to display in the context drawer.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum ContextPage {
    #[default]
    About,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuAction {
    About,
}

impl menu::action::MenuAction for MenuAction {
    type Message = Message;

    fn message(&self) -> Self::Message {
        match self {
            MenuAction::About => Message::ToggleContextPage(ContextPage::About),
        }
    }
}
