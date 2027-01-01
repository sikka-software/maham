#![cfg(target_arch = "wasm32")]

mod github;
mod updates;

use github::{Auth, GitHubRuntime, GitHubTaskStore};
use updates::WebUpdatePlatform;
use maham_engine::Engine;
use maham_ui::MahamApp;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = mahamShowLoading, catch)]
    fn js_show_loading() -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = window, js_name = mahamAppReady, catch)]
    fn js_app_ready() -> Result<(), JsValue>;

    #[wasm_bindgen(js_namespace = window, js_name = mahamAuthError, catch)]
    fn js_auth_error(message: &str) -> Result<(), JsValue>;
}

/// Entry point injected by Trunk.
///
/// The landing page is plain HTML and the wasm module is only mounted after
/// the user has connected GitHub and chosen a repository.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();

    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let hash = window.location().hash().unwrap_or_default();
    if hash != "#app" {
        return Ok(());
    }

    let Some(auth) = read_auth(&window) else {
        // The landing script owns the "sign in" prompt.
        return Ok(());
    };

    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let canvas = document
        .get_element_by_id("maham_canvas")
        .ok_or_else(|| JsValue::from_str("missing #maham_canvas"))?;
    let canvas: web_sys::HtmlCanvasElement = canvas
        .dyn_into()
        .map_err(|_| JsValue::from_str("#maham_canvas is not a canvas"))?;

    let _ = js_show_loading();

    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = open_workspace(canvas, auth).await {
            let _ = js_auth_error(&err);
        }
    });

    Ok(())
}

async fn open_workspace(canvas: web_sys::HtmlCanvasElement, auth: Auth) -> Result<(), String> {
    let state = github::load(&auth).await?;
    let store = Box::new(GitHubTaskStore::new(state.clone()));
    let engine =
        Engine::from_store(store).map_err(|err| format!("Could not open the repository: {err}"))?;

    let runner = eframe::WebRunner::new();
    let options = eframe::WebOptions::default();
    let app_auth = auth.clone();

    let result = runner
        .start(
            canvas,
            options,
            Box::new(move |cc| Ok(Box::new(WebApp::new(cc, engine, app_auth, state)))),
        )
        .await;

    match result {
        Ok(()) => {
            let _ = js_app_ready();
            Ok(())
        }
        Err(err) => Err(format!(
            "Could not start the web app: {}",
            err.as_string().unwrap_or_else(|| format!("{err:?}"))
        )),
    }
}

fn read_auth(window: &web_sys::Window) -> Option<Auth> {
    let session = window.session_storage().ok().flatten();
    let local = window.local_storage().ok().flatten();

    for storage in [session, local].into_iter().flatten() {
        let Ok(Some(raw)) = storage.get_item("maham.github") else {
            continue;
        };
        if let Ok(auth) = serde_json::from_str::<Auth>(&raw) {
            return Some(auth);
        }
    }

    None
}

struct WebApp {
    inner: MahamApp,
    git: GitHubRuntime,
}

impl WebApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        engine: Engine,
        auth: Auth,
        state: std::sync::Arc<std::sync::Mutex<github::GitHubState>>,
    ) -> Self {
        Self {
            inner: MahamApp::new(cc, engine, Box::new(WebUpdatePlatform::default())),
            git: GitHubRuntime::new(auth, state),
        }
    }
}

impl eframe::App for WebApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, frame: &mut eframe::Frame) {
        self.inner.ui(ui, frame);
        self.git.poll();
        if self.git.has_pending() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}
