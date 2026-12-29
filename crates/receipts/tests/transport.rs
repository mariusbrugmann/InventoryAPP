use std::io::Read;
use std::net::TcpListener;

use inv_core::{ErrorKind, PrinterConnection};
use inv_receipts::send;

fn network(host: &str, port: u16) -> PrinterConnection {
    PrinterConnection::Network {
        host: host.into(),
        port,
    }
}

#[test]
fn bytes_arrive_by_host_name() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let mut got = Vec::new();
        listener.accept().unwrap().0.read_to_end(&mut got).unwrap();
        got
    });
    let data = vec![7u8; 100_000];
    send(&network("localhost", port), &data).unwrap();
    assert_eq!(server.join().unwrap(), data);
}

#[test]
fn refused_connection_names_the_host() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let err = send(&network("127.0.0.1", port), b"x").unwrap_err();
    assert_eq!(err.kind, ErrorKind::Printer);
    assert!(
        err.message.contains("127.0.0.1") && err.message.contains("switched on"),
        "{err}"
    );
}

#[test]
fn bad_addresses() {
    assert_eq!(
        send(&network("  ", 9100), b"x").unwrap_err().kind,
        ErrorKind::Validation
    );
    let err = send(&network("no-such-printer.invalid", 9100), b"x").unwrap_err();
    assert!(err.message.contains("no-such-printer.invalid"), "{err}");
}

#[test]
fn printer_names_that_look_like_options_are_refused() {
    for name in ["", "-o", "a\nb", "a\0b"] {
        let err = send(&PrinterConnection::System { name: name.into() }, b"x").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation, "{name:?}");
    }
}
