//! Local model files: the manifest that lists them and the download manager
//! that fetches and verifies them (SPEC §5.7).

mod download;
mod manifest;

pub use download::{DownloadError, Downloader, Progress};
pub use manifest::{Manifest, ManifestError, ModelEntry, ModelFile, ModelRole, MANIFEST_VERSION};
