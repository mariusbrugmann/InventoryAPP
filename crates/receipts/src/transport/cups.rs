use std::io::{ErrorKind, Write};
use std::process::{Command, Stdio};

use inv_core::ApiResult;

use super::printer_error;

pub fn send(name: &str, data: &[u8]) -> ApiResult<()> {
    let failed = |cause: String| {
        printer_error(format!(
            "Could not print to \"{name}\". Check that the printer is switched on. ({cause})"
        ))
    };
    let mut child = Command::new("lp")
        .args(["-d", name, "-o", "raw"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    // Dropping the handle closes stdin, which is what tells lp the job is complete.
    let written = child.stdin.take().map(|mut stdin| stdin.write_all(data));
    let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
    if !output.status.success() {
        return Err(failed(String::from_utf8_lossy(&output.stderr).trim().to_string()));
    }
    match written {
        Some(Err(e)) => Err(failed(e.to_string())),
        _ => Ok(()),
    }
}

pub fn printers() -> ApiResult<Vec<String>> {
    match Command::new("lpstat").arg("-e").output() {
        // lpstat fails when no destination exists, which is an empty list.
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()),
        Ok(_) => Ok(Vec::new()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(printer_error(format!("Could not list the printers. ({e})"))),
    }
}
