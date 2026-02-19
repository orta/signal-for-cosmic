// SPDX-License-Identifier: MPL-2.0

use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::{Alignment, Length};
use cosmic::prelude::*;
use cosmic::widget;

use crate::app::Message;
use crate::fl;
use crate::signal::types::DisplayMessage;

/// View for an active conversation: message list + compose box.
pub fn view_conversation<'a>(
    messages: &'a [DisplayMessage],
    compose_text: &'a str,
    conversation_title: &'a str,
) -> Element<'a, Message> {
    let mut col = widget::column::with_capacity(3).spacing(8).height(Length::Fill);

    // Header with conversation title.
    col = col.push(
        widget::container(widget::text::title3(conversation_title.to_string()))
            .padding([8, 16]),
    );

    // Message list (scrollable).
    let message_list = view_message_list(messages);
    col = col.push(message_list);

    // Compose bar at the bottom.
    let compose = view_compose_bar(compose_text);
    col = col.push(compose);

    col.into()
}

/// View when no conversation is selected.
pub fn view_no_conversation<'a>() -> Element<'a, Message> {
    widget::container(
        widget::text::body(fl!("select-conversation")),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .into()
}

/// Scrollable message list.
fn view_message_list<'a>(messages: &'a [DisplayMessage]) -> Element<'a, Message> {
    let mut col = widget::column::with_capacity(messages.len()).spacing(8).padding(16);

    for msg in messages {
        col = col.push(message_bubble(msg));
    }

    widget::scrollable(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .anchor_bottom()
        .into()
}

/// A single message bubble.
fn message_bubble<'a>(msg: &'a DisplayMessage) -> Element<'a, Message> {
    let time_str = msg.timestamp.format("%H:%M").to_string();

    let header = widget::row::with_capacity(2)
        .push(widget::text::caption(&msg.sender_name))
        .push(widget::text::caption(time_str))
        .spacing(8)
        .align_y(Alignment::Center);

    let body = widget::text::body(&msg.body);

    let bubble = widget::column::with_capacity(2)
        .push(header)
        .push(body)
        .spacing(4);

    let align = if msg.is_outgoing {
        Horizontal::Right
    } else {
        Horizontal::Left
    };

    widget::container(
        widget::container(bubble)
            .padding(12)
            .max_width(500)
            .class(cosmic::theme::Container::Card),
    )
    .width(Length::Fill)
    .align_x(align)
    .into()
}

/// Compose bar with text input and send button.
fn view_compose_bar<'a>(compose_text: &'a str) -> Element<'a, Message> {
    let input = widget::text_input(fl!("compose-placeholder"), compose_text)
        .on_input(Message::ComposeChanged)
        .on_submit(|_| Message::SendMessage);

    let send_enabled = !compose_text.trim().is_empty();
    let mut send_btn = widget::button::suggested(fl!("send-button"));
    if send_enabled {
        send_btn = send_btn.on_press(Message::SendMessage);
    }

    let bar = widget::row::with_capacity(2)
        .push(input)
        .push(send_btn)
        .spacing(8)
        .align_y(Alignment::Center)
        .padding(8);

    widget::container(bar).width(Length::Fill).into()
}
