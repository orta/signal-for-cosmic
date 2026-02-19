// SPDX-License-Identifier: MPL-2.0

use cosmic::iced::alignment::Horizontal;
use cosmic::iced::{Alignment, Length};
use cosmic::prelude::*;
use cosmic::widget;

use crate::app::Message;
use crate::fl;

/// View for the unlinked state — shows a "Link Device" button.
pub fn view_unlinked<'a>() -> Element<'a, Message> {
    let content = widget::column::with_capacity(3)
        .push(widget::text::title1(fl!("link-device-title")))
        .push(widget::text::body(fl!("link-device-description")))
        .push(
            widget::button::suggested(fl!("link-device-button"))
                .on_press(Message::StartLinking),
        )
        .spacing(16)
        .align_x(Alignment::Center);

    widget::container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .into()
}

/// View for the linking state — shows a QR code to scan.
pub fn view_linking<'a>(qr_url: &str) -> Element<'a, Message> {
    let mut content = widget::column::with_capacity(3)
        .spacing(16)
        .align_x(Alignment::Center);

    content = content.push(widget::text::title1(fl!("scan-qr-title")));
    content = content.push(widget::text::body(fl!("scan-qr-description")));

    // Generate QR code image.
    if let Some(handle) = generate_qr_image(qr_url) {
        content = content.push(
            widget::image::Image::new(handle)
                .width(280)
                .height(280),
        );
    } else {
        // Fallback: show the URL as text if QR generation fails.
        content = content.push(widget::text::body(qr_url.to_string()));
    }

    widget::container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .into()
}

/// View for when linking has failed.
pub fn view_linking_failed<'a>(error: &str) -> Element<'a, Message> {
    let content = widget::column::with_capacity(3)
        .push(widget::text::title1(fl!("link-failed-title")))
        .push(widget::text::body(error.to_string()))
        .push(
            widget::button::suggested(fl!("link-device-retry"))
                .on_press(Message::StartLinking),
        )
        .spacing(16)
        .align_x(Alignment::Center);

    widget::container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .into()
}

/// Generate a QR code as an iced image Handle.
fn generate_qr_image(data: &str) -> Option<widget::image::Handle> {
    use image::{Luma, ImageEncoder};
    use qrcode::QrCode;

    let code = QrCode::new(data.as_bytes()).ok()?;
    let img = code.render::<Luma<u8>>().quiet_zone(true).build();

    // Scale up the QR code for better visibility.
    let scaled = image::imageops::resize(
        &img,
        280,
        280,
        image::imageops::FilterType::Nearest,
    );

    // Encode as PNG bytes.
    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            scaled.as_raw(),
            scaled.width(),
            scaled.height(),
            image::ExtendedColorType::L8,
        )
        .ok()?;

    Some(widget::image::Handle::from_bytes(png_bytes))
}
