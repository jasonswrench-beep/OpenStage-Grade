// SPDX-License-Identifier: Apache-2.0
//! OpenStage Grade: rubric-based grading that keeps every file, score and comment on the instructor's own computer.

pub mod annotate;
pub mod answers;
pub mod backup;
pub mod catalog;
#[macro_use]
pub mod checks;
pub mod crypto;
pub mod export;
pub mod grammar;
pub mod patterns;
pub mod incoming;
pub mod media;
pub mod office;
pub mod pages;
pub mod pdf;
pub mod pdf_text;
pub mod privacy;
pub mod project;
pub mod ready;
pub mod rich;
pub mod roster;
pub mod rubric_import;
pub mod score;
pub mod work;
pub mod word_links;
pub mod workbook;
mod xml;

mod commands;

use std::sync::Mutex;

/// The course that is open, if any. One course at a time.
#[derive(Default)]
pub struct AppState {
    pub course: Mutex<Option<project::Project>>,
    /// A locked course's audio or video file, unsealed in memory while it is shown.
    pub media: Mutex<Option<media::Held>>,
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .register_uri_scheme_protocol("osgmedia", |ctx, request| {
            use tauri::Manager;
            let state = ctx.app_handle().state::<AppState>();
            let range = request.headers().get("range").and_then(|v| v.to_str().ok()).map(str::to_string);
            let held = state.media.lock().ok();
            let r = media::respond(held.as_ref().and_then(|g| g.as_ref()), request.uri().path(), range.as_deref());
            let mut b = tauri::http::Response::builder().status(r.status);
            for (k, v) in r.headers {
                b = b.header(k, v);
            }
            b.body(r.body).unwrap_or_default()
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running OpenStage Grade");
}
