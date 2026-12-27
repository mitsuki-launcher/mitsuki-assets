//! Helpers for the files every Unity game ships.

use mitsuki_module::anyhow::Result;
use mitsuki_module::folder;

use crate::path::join;

/// The product name in the `app.info` file inside `data_folder`.
pub fn product(data_folder: &str) -> Result<Option<String>> {
    let Some(raw) = folder::read(&join(&[data_folder, "app.info"]))? else {
        return Ok(None);
    };
    Ok(String::from_utf8_lossy(&raw)
        .lines()
        .nth(1)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string))
}
