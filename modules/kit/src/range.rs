//! Ranged downloads of remote files.

use mitsuki_module::anyhow::{Result, bail};
use mitsuki_module::http::Request;

/// Downloads `len` bytes of a url from `start`.
/// It fails when the server ignores the byte range.
pub fn read_range(url: &str, start: u64, len: u64) -> Result<Vec<u8>> {
    let body = Request::get(url)
        .header("Range", format!("bytes={start}-{}", start + len - 1))
        .send()?
        .check()?
        .body;
    if body.len() as u64 != len {
        bail!("{url} ignored the byte range");
    }
    Ok(body)
}
