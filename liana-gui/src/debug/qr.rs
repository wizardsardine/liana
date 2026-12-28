//! Gallery of the QR widgets exposed by `liana_ui::component::qr`.

use bwk_bbqr::Progress;
use bwk_qr::{config::QrSize, encoder::Encoder};
use liana_ui::{
    component::{
        modal::ModalWidth,
        qr::{self, Brightness},
    },
    theme,
    widget::{Container, Element},
};

use crate::debug::{DebugMessage, Sample};

const SAMPLE_URI: &str = "bitcoin:bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq?index=0";
const QR_SAMPLE_W: u32 = 500;

fn sample(el: Element<'static, DebugMessage>) -> Container<'static, DebugMessage> {
    Container::new(el).width(QR_SAMPLE_W)
}

#[rustfmt::skip]
fn qr_widgets() -> Sample<4> {
    let style = theme::qr_code::qr_code(&theme::Theme::default());
    let text_qr = qr::text(style, SAMPLE_URI, None).expect("sample URI encodes");
    let encoded = Encoder::new(QrSize::S125)
        .encode_text(SAMPLE_URI)
        .expect("sample URI encodes");
    let handle = qr::paint(style, Brightness::default(), &encoded);
    let progress = Progress {
        received: vec![true, true, false, true, false, false],
        last: 3,
    };
    let progress_bar = qr::progress(&progress, ModalWidth::XL).expect("multi-part progress");
    let slider = qr::setting_slider("Density".to_string(), 0..=2, 1, |_| (), ());
    [
        (sample(text_qr),                     "liana_ui::component::qr::text(style, uri, None)"),
        (sample(qr::frame(&handle, false, ())), "liana_ui::component::qr::frame(&handle, false, msg)"),
        (sample(progress_bar),                "liana_ui::component::qr::progress(&progress, ModalWidth::XL)"),
        (sample(slider),                      "liana_ui::component::qr::setting_slider(\"Density\", 0..=2, 1, ..)"),
    ]
}

crate::debug_page!("QR debug view", [[("QR widgets", qr_widgets())]],);
