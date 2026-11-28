#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// Entry point injected by Trunk. The browser build starts in the in-memory
/// demo workspace so it is useful without any local filesystem access.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();

    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let canvas = document
        .get_element_by_id("maham_canvas")
        .ok_or_else(|| JsValue::from_str("missing #maham_canvas"))?;
    let canvas: web_sys::HtmlCanvasElement = canvas
        .dyn_into()
        .map_err(|_| JsValue::from_str("#maham_canvas is not a canvas"))?;

    let web_options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async move {
        let runner = eframe::WebRunner::new();
        let result = runner
            .start(
                canvas,
                web_options,
                Box::new(|cc| Ok(Box::new(maham_ui::MahamApp::for_web(cc)))),
            )
            .await;
        if let Err(err) = result {
            web_sys::console::error_1(&err);
        }
    });

    Ok(())
}
