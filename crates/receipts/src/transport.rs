use std::io::{self, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

use inv_core::{ApiError, ApiResult, ErrorKind, PrinterConnection};

#[cfg(not(windows))]
#[path = "transport/cups.rs"]
mod spooler;
#[cfg(windows)]
#[path = "transport/windows.rs"]
mod spooler;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// Delivers printer bytes over the network or through the system spooler.
pub fn send(connection: &PrinterConnection, data: &[u8]) -> ApiResult<()> {
    match connection {
        PrinterConnection::Network { host, port } => network(host.trim(), *port, data),
        PrinterConnection::System { name } => {
            // A leading dash would be read as an option by `lp`.
            if name.trim().is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
                return Err(ApiError::invalid("name", "Choose a printer from the list."));
            }
            spooler::send(name, data)
        }
    }
}

/// Printers installed on this computer.
pub fn system_printers() -> ApiResult<Vec<String>> {
    spooler::printers()
}

fn printer_error(message: String) -> ApiError {
    ApiError::new(ErrorKind::Printer, message)
}

fn network(host: &str, port: u16, data: &[u8]) -> ApiResult<()> {
    if host.is_empty() {
        return Err(ApiError::invalid("host", "Enter the printer's IP address or name."));
    }
    let failed = |cause: io::Error| {
        printer_error(format!(
            "Could not print to {host} (port {port}). Check that the printer is switched on, \
             on the same network, and that the address is right. ({cause})"
        ))
    };
    let mut last = io::Error::new(io::ErrorKind::NotFound, "the name has no address");
    for address in (host, port).to_socket_addrs().map_err(failed)? {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(mut stream) => {
                return stream
                    .set_write_timeout(Some(WRITE_TIMEOUT))
                    .and_then(|()| stream.write_all(data))
                    .and_then(|()| stream.shutdown(Shutdown::Write))
                    .map_err(failed);
            }
            Err(cause) => last = cause,
        }
    }
    Err(failed(last))
}
