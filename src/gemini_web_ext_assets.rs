//! Embedded Chrome extension assets and ZIP export builder for `builtin:gemini-web`.

use anyhow::Result;

#[derive(rust_embed::RustEmbed)]
#[folder = "extensions/gemini-web-bridge/"]
struct ExtensionAssets;

/// Build an in-memory ZIP archive of the built-in Chrome extension (`extensions/gemini-web-bridge/`).
/// Embedded at compile time via `rust-embed` so standalone `mcp-server-box` binaries can export
/// all extension files (manifest, scripts, popup UI, icons) anywhere.
pub fn build_extension_zip_bytes() -> Result<Vec<u8>> {
    use std::io::Write;

    let mut file_names: Vec<String> = ExtensionAssets::iter().map(|s| s.to_string()).collect();
    file_names.sort();

    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for rel_path in file_names {
            if let Some(asset) = ExtensionAssets::get(&rel_path) {
                let normalized = rel_path.replace('\\', "/");
                let zip_entry = format!("gemini-web-bridge/{normalized}");
                writer.start_file(zip_entry, opts)?;
                writer.write_all(asset.data.as_ref())?;
            }
        }
        writer.finish()?;
    }
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_extension_zip_contains_all_assets() {
        use std::io::Read;

        let bytes = build_extension_zip_bytes().expect("zip build should succeed");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .expect("should produce valid zip archive");
        let mut names = Vec::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).expect("zip entry");
            let name = f.name().to_string();
            assert!(
                !name.contains('\\'),
                "zip entry must use forward slashes: {name}"
            );
            if name.ends_with(".json") || name.ends_with(".js") || name.ends_with(".html") {
                let mut text = String::new();
                f.read_to_string(&mut text).expect("utf-8 extension asset");
                let lower = text.to_ascii_lowercase();
                for forbidden in [
                    "kirktools",
                    "chromewebstore",
                    "nativemessaging",
                    "pcikojpobkohmeahagbdimhofmcddbbg",
                    "google-ai-hub",
                ] {
                    assert!(
                        !lower.contains(forbidden),
                        "forbidden token '{forbidden}' found in {name}"
                    );
                }
            }
            names.push(name);
        }
        for required in [
            "gemini-web-bridge/manifest.json",
            "gemini-web-bridge/background.js",
            "gemini-web-bridge/content.js",
            "gemini-web-bridge/antigravity-background.js",
            "gemini-web-bridge/chunks/utils.js",
            "gemini-web-bridge/popup.html",
            "gemini-web-bridge/popup.js",
            "gemini-web-bridge/popup.css",
            "gemini-web-bridge/icons/icon-128.png",
        ] {
            assert!(
                names.iter().any(|n| n == required),
                "missing {required} in extension zip: {names:?}"
            );
        }
    }
}
