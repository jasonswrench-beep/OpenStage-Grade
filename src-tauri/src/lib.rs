// SPDX-License-Identifier: Apache-2.0
//! OpenStage Grade: rubric-based grading that keeps every file, score and comment on the instructor's own computer.

pub mod annotate;
pub mod answers;
pub mod crypto;
pub mod export;
pub mod office;
pub mod pdf;
pub mod privacy;
pub mod project;
pub mod roster;
pub mod score;
pub mod work;
pub mod workbook;

mod commands;

use std::sync::Mutex;

/// The course that is open, if any. One course at a time.
#[derive(Default)]
pub struct AppState {
    pub course: Mutex<Option<project::Project>>,
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running OpenStage Grade");
}
