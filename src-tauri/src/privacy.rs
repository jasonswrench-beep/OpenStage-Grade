// SPDX-License-Identifier: Apache-2.0
//! Privacy checks. The app makes no network calls while grading, and the window's content security policy allows connections only to
//! the app itself. The one network use is the AI model download the instructor starts in Settings (ai.rs), which sends no student or
//! course data. This module warns when a course folder sits inside a folder that a cloud service syncs,
//! because then the service, not this app, copies student work off the computer.

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncWarning {
    pub service: String,
    pub message: String,
}

/// Folder names that cloud services sync. Matched against each part of the path, case-insensitively.
const MARKERS: &[(&str, &str)] = &[
    ("onedrive", "OneDrive"),
    ("dropbox", "Dropbox"),
    ("google drive", "Google Drive"),
    ("googledrive", "Google Drive"),
    ("my drive", "Google Drive"),
    ("icloud drive", "iCloud"),
    ("iclouddrive", "iCloud"),
    ("mobile documents", "iCloud"),
    ("box", "Box"),
    ("box sync", "Box"),
];

pub fn sync_warning(path: &Path) -> Option<SyncWarning> {
    let full = path.to_string_lossy().to_lowercase().replace('\\', "/");
    // Known sync roots from the environment (Windows sets these for OneDrive).
    for var in ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"] {
        if let Ok(root) = std::env::var(var) {
            let root = root.to_lowercase().replace('\\', "/");
            if !root.is_empty() && full.starts_with(&root) {
                return Some(warning("OneDrive"));
            }
        }
    }
    for part in path.components() {
        let p = part.as_os_str().to_string_lossy().to_lowercase();
        for (marker, service) in MARKERS {
            if p == *marker || (marker.len() > 3 && p.starts_with(&format!("{marker} -"))) || p.starts_with(&format!("{marker} (")) {
                return Some(warning(service));
            }
        }
        if p.starts_with("onedrive") {
            return Some(warning("OneDrive"));
        }
    }
    if full.contains("/library/cloudstorage/") || full.contains("/library/mobile documents/") {
        return Some(warning("a cloud storage service"));
    }
    None
}

fn warning(service: &str) -> SyncWarning {
    SyncWarning {
        service: service.to_string(),
        message: format!(
            "This course folder appears to be inside a folder synced by {service}. OpenStage Grade itself sends nothing anywhere, but the sync \
             service will copy the student work and grades in this folder to its servers. To keep student data on this computer only, move the \
             course to a folder that is not synced, such as one directly under your user folder or on a local drive."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_sync_folders() {
        assert_eq!(sync_warning(Path::new("C:/Users/x/OneDrive - College/Grading")).unwrap().service, "OneDrive");
        assert_eq!(sync_warning(Path::new("C:/Users/x/Dropbox/Courses")).unwrap().service, "Dropbox");
        assert_eq!(sync_warning(Path::new("G:/My Drive/COMM")).unwrap().service, "Google Drive");
        assert!(sync_warning(Path::new("/Users/x/Library/CloudStorage/Something/c")).is_some());
        assert!(sync_warning(Path::new("C:/Users/x/Grading/COMM 101")).is_none());
        assert!(sync_warning(Path::new("C:/Users/x/Boxes/COMM")).is_none());
    }
}
