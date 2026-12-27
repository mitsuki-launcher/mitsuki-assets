//! Helpers shared by the modules in this workspace.
//!
//! Anything more than one module needs goes here instead of the [`mitsuki_module`] contract.
//! A new helper here never needs an Mitsuki release.

#[cfg(feature = "crypto")]
pub mod crypto;
pub mod de;
pub mod gzip;
pub mod hex;
pub mod path;
pub mod plan;
pub mod range;
#[cfg(feature = "seven_zip")]
pub mod seven_zip;
pub mod showcase;
pub mod unity;
pub mod version;
pub mod web_cache;
pub mod zip;
