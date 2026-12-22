//! Exchange rates from the network.

use glasslet_calc_core::currency;
use glasslet_calc_core::currency::Rates;
use glasslet_calc_core::keys::Mode;
use glasslet_shell::time::now_ms;
use slint::ComponentHandle;

use super::app::App;
use super::{AppWindow, platform};

fn get_text(agent: &ureq::Agent, url: &str) -> Option<String> {
    agent.get(url).call().ok()?.body_mut().read_to_string().ok()
}

/// Fetch rates on a worker thread (`QCalc`'s two sources, merged); the
/// result comes back to the UI thread through the window.
pub fn fetch_rates(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let tls = platform::tls();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(std::time::Duration::from_secs(15)))
            .build()
            .into();
        let fr = get_text(&agent, currency::FRANKFURTER_URL)
            .and_then(|t| currency::parse_frankfurter(&t));
        let fa = get_text(&agent, currency::FAWAZAHMED0_URL)
            .or_else(|| get_text(&agent, currency::FAWAZAHMED0_FALLBACK_URL))
            .and_then(|t| currency::parse_fawazahmed0(&t));
        let rates = Rates::merge(fr, fa, now_ms());
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_rates_fetched(rates.map_or_else(String::new, |r| r.to_json()).into());
        });
    });
}

/// In currency mode, fetch when the rates are over 12 hours old (only
/// then: other modes make no network requests).
pub fn maybe_fetch(app: &mut App, ui: &AppWindow) {
    if app.mode() == Mode::Currency && !app.fetching && app.rates.is_stale(now_ms()) {
        app.fetching = true;
        fetch_rates(ui.as_weak());
    }
}
