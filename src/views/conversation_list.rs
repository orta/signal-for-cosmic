// SPDX-License-Identifier: MPL-2.0

use cosmic::iced::{Alignment, Length};
use cosmic::prelude::*;
use cosmic::widget;

use crate::app::Message;
use crate::fl;
use crate::signal::types::{ConversationSummary, ThreadId};

/// View for the conversation list panel.
pub fn view_conversation_list<'a>(
    conversations: &'a [ConversationSummary],
    active_thread: Option<&ThreadId>,
) -> Element<'a, Message> {
    if conversations.is_empty() {
        return widget::container(
            widget::text::body(fl!("no-conversations")),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(cosmic::iced::alignment::Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .into();
    }

    let mut list = widget::column::with_capacity(conversations.len()).spacing(2);

    for convo in conversations {
        let is_active = active_thread.is_some_and(|t| t == &convo.thread);
        let item = conversation_item(convo, is_active);
        list = list.push(item);
    }

    widget::scrollable(list)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A single conversation item in the list.
fn conversation_item<'a>(
    convo: &'a ConversationSummary,
    is_active: bool,
) -> Element<'a, Message> {
    let title = widget::text::heading(&convo.title);

    let preview = if let Some(ref msg) = convo.last_message {
        let truncated: String = msg.chars().take(50).collect();
        widget::text::body(truncated)
    } else {
        widget::text::caption(fl!("no-messages"))
    };

    let timestamp_text = convo
        .last_timestamp
        .map(|ts| ts.format("%H:%M").to_string())
        .unwrap_or_default();

    let top_row = widget::row::with_capacity(2)
        .push(title)
        .push(
            widget::container(widget::text::caption(timestamp_text))
                .width(Length::Shrink),
        )
        .align_y(Alignment::Center)
        .spacing(8)
        .width(Length::Fill);

    let content = widget::column::with_capacity(2)
        .push(top_row)
        .push(preview)
        .spacing(4)
        .width(Length::Fill);

    let padded = widget::container(content).padding(12).width(Length::Fill);

    let thread = convo.thread.clone();
    widget::button::custom(padded)
        .on_press(Message::SelectConversation(thread))
        .width(Length::Fill)
        .class(if is_active {
            cosmic::theme::Button::HeaderBar
        } else {
            cosmic::theme::Button::Text
        })
        .into()
}
