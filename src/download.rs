use anyhow::{Context, Result};
use std::path::Path;

/// Keep the original ring TLS provider when using newer ureq releases.
/// Initialize lazily before the first HTTP request, including library tests.
pub fn get(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    static PROVIDER: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    PROVIDER.get_or_init(|| {
        // ring lacks post-quantum key exchange, but preserves the existing
        // i686 and ARM64 Windows compiler requirements. Moving to AWS-LC
        // needs separate cross-platform toolchain validation.
        #[allow(deprecated, reason = "retain the supported ring build path")]
        rustls::crypto::ring::default_provider()
            .install_default()
            .expect("initialize the ring TLS provider");
    });
    ureq::get(url)
}

pub fn download(url: &str, path: &Path) -> Result<()> {
    let mut request = get(url);
    if let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) {
        request = request.header("If-Modified-Since", httpdate::fmt_http_date(modified));
    }
    let response = request
        .call()
        .with_context(|| tr!("download-failure", "url" => url))?;
    if response.status() == 304 {
        return Ok(());
    }
    let modified = response
        .headers()
        .get("Last-Modified")
        .and_then(|s| s.to_str().ok())
        .and_then(|s| httpdate::parse_http_date(s).ok());
    let bytes = response
        .into_body()
        .with_config()
        .limit(128 * 1024 * 1024)
        .read_to_vec()?;
    crate::files::atomic_write(path, &bytes)?;
    if let Some(modified) = modified {
        std::fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(modified)?;
    }
    Ok(())
}
