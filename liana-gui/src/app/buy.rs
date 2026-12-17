use std::fmt;

/// Partner page opened by the Buy and Sell buttons.
const BUY_URL: &str = "https://partners.lianawallet.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuyAction {
    Buy,
    Sell,
}

impl fmt::Display for BuyAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        })
    }
}

/// What the home page shows, sent to the partner page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeState {
    Funded,
    /// Zero balance, with a payment history.
    Zero,
    /// New wallet, no payment history.
    Empty,
    /// Restored wallet showing the rescan banner.
    Restored,
    Syncing,
}

impl fmt::Display for HomeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Funded => "funded",
            Self::Zero => "zero",
            Self::Empty => "empty",
            Self::Restored => "restored",
            Self::Syncing => "syncing",
        })
    }
}

pub fn buy_url(
    action: BuyAction,
    state: HomeState,
    variant: liana_ui::Variant,
    version: &str,
) -> String {
    let app = match variant {
        liana_ui::Variant::Liana => "liana",
        liana_ui::Variant::LianaBusiness => "business",
    };
    format!("{BUY_URL}/{action}?app={app}&state={state}&v={version}")
}

#[cfg(test)]
mod tests {
    use crate::app::buy::{buy_url, BuyAction, HomeState};

    #[test]
    fn url() {
        assert_eq!(
            buy_url(
                BuyAction::Buy,
                HomeState::Funded,
                liana_ui::Variant::Liana,
                "16.0-dev"
            ),
            "https://partners.lianawallet.com/buy?app=liana&state=funded&v=16.0-dev"
        );
        assert_eq!(
            buy_url(
                BuyAction::Sell,
                HomeState::Empty,
                liana_ui::Variant::LianaBusiness,
                "2.0-dev"
            ),
            "https://partners.lianawallet.com/sell?app=business&state=empty&v=2.0-dev"
        );
    }
}
