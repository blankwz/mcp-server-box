use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "web/dist"]
struct WebAssets;

pub async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };

    if let Some(file) = WebAssets::get(target) {
        return serve_file(target, file.data.into_owned());
    }

    // SPA fallback to index.html for client-side routes (skip /api/* and /mcp*)
    if !target.starts_with("api/") && !target.starts_with("mcp") {
        if let Some(index) = WebAssets::get("index.html") {
            return serve_file("index.html", index.data.into_owned());
        }
    }

    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn serve_file(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, mime.as_ref().to_string())],
        bytes,
    )
        .into_response()
}
