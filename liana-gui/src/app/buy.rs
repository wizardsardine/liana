use std::fmt;

/// Partner page opened by the Buy and Sell buttons.
const BUY_URL: &str = "https://partners.lianawallet.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuyAction {
    Buy,
    Sell,
    /// Buy button of the card shown on a new wallet with no history.
    Fund,
}

impl fmt::Display for BuyAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
            Self::Fund => "fund",
        })
    }
}

pub fn buy_url(action: BuyAction, variant: liana_ui::Variant) -> String {
    let app = match variant {
        liana_ui::Variant::Liana => "liana",
        liana_ui::Variant::LianaBusiness => "business",
    };
    format!("{BUY_URL}/{action}?app={app}")
}

#[cfg(test)]
mod tests {
    use crate::app::buy::{buy_url, BuyAction};

    #[test]
    fn url() {
        assert_eq!(
            buy_url(BuyAction::Buy, liana_ui::Variant::Liana),
            "https://partners.lianawallet.com/buy?app=liana"
        );
        assert_eq!(
            buy_url(BuyAction::Sell, liana_ui::Variant::LianaBusiness),
            "https://partners.lianawallet.com/sell?app=business"
        );
        assert_eq!(
            buy_url(BuyAction::Fund, liana_ui::Variant::Liana),
            "https://partners.lianawallet.com/fund?app=liana"
        );
    }
}
