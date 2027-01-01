//! Release-channel check for the browser build.
//!
//! The check runs as an async fetch (never blocking the UI thread) and the
//! result is handed to the shared UI through [`Platform::poll_update_check`],
//! the same pattern the GitHub sync runtime uses.

use std::sync::{Arc, Mutex};

use maham_ui::{version_is_newer, Platform, CURRENT_VERSION, LATEST_RELEASE_API_URL};
use wasm_bindgen::prelude::*;

/// Delay between the Refresh click and the actual reload. The GitHub sync
/// runtime commits on a 1400 ms debounce, so reloading a little later lets
/// the last edit land instead of dropping it with the page.
const RELOAD_DELAY_MS: i32 = 1600;

type UpdateResult = Result<Option<String>, String>;

/// Browser platform with a working update check: newer release → the UI
/// shows its banner, and Refresh reloads this page onto the new build.
#[derive(Default)]
pub struct WebUpdatePlatform {
    result: Arc<Mutex<Option<UpdateResult>>>,
    in_flight: bool,
}

impl Platform for WebUpdatePlatform {
    fn supports_update_checks(&self) -> bool {
        true
    }

    fn update_via_reload(&self) -> bool {
        true
    }

    fn begin_update_check(&mut self) {
        if self.in_flight {
            return;
        }
        self.in_flight = true;
        let result = Arc::clone(&self.result);
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = fetch_latest_tag().await;
            if let Ok(mut slot) = result.lock() {
                *slot = Some(outcome);
            }
        });
    }

    fn poll_update_check(&mut self) -> Option<UpdateResult> {
        let taken = self.result.lock().ok().and_then(|mut slot| slot.take());
        if taken.is_some() {
            self.in_flight = false;
        }
        taken
    }

    fn reload_for_update(&mut self) -> bool {
        schedule_reload();
        true
    }
}

async fn fetch_latest_tag() -> UpdateResult {
    // A changing query keeps the browser (and any CDN) from serving a
    // cached "latest" response when a newer release is already out.
    let bust = js_sys::Date::now() as u64;
    let url = format!("{LATEST_RELEASE_API_URL}?maham_check={bust}");
    let response = gloo_net::http::Request::get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| format!("could not reach the update server: {err}"))?;
    if !response.ok() {
        return Err("the update server could not be reached".to_owned());
    }
    let payload: serde_json::Value = response
        .json()
        .await
        .map_err(|_| "unexpected response from the update server".to_owned())?;
    let tag = payload
        .get("tag_name")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "unexpected response from the update server".to_owned())?;
    if version_is_newer(tag, CURRENT_VERSION) {
        Ok(Some(tag.to_owned()))
    } else {
        Ok(None)
    }
}

fn schedule_reload() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let callback = Closure::once_into_js(|| {
        if let Some(window) = web_sys::window() {
            let _ = window.location().reload();
        }
    });
    let callback: js_sys::Function = callback.unchecked_into();
    let _ =
        window.set_timeout_with_callback_and_timeout_and_arguments_0(&callback, RELOAD_DELAY_MS);
}
