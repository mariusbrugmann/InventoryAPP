use std::fmt::Write;

use inv_core::{ApiError, ApiResult};
use qrcode::{Color, QrCode};

/// Blank modules around the code that scanners need.
const QUIET: usize = 4;

/// A QR code as `<svg>` that takes the surrounding text colour.
pub fn svg(data: &str) -> ApiResult<String> {
    let code =
        QrCode::new(data).map_err(|_| ApiError::internal("The pairing QR code could not be drawn."))?;
    let width = code.width();
    let mut path = String::new();
    for (i, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            // Writing to a String cannot fail.
            let _ = write!(path, "M{} {}h1v1h-1z", i % width + QUIET, i / width + QUIET);
        }
    }
    let side = width + 2 * QUIET;
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}" shape-rendering="crispEdges"><path fill="currentColor" d="{path}"/></svg>"#
    ))
}
