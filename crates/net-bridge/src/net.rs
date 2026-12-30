use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};

use inv_core::{ApiError, ApiResult, ErrorKind};

/// Connecting a UDP socket sends nothing; it only asks which local address would be used.
/// The later targets cover a shop network that has no route to the internet.
const ROUTE_PROBES: [Ipv4Addr; 4] = [
    Ipv4Addr::new(8, 8, 8, 8),
    Ipv4Addr::new(192, 168, 1, 1),
    Ipv4Addr::new(10, 0, 0, 1),
    Ipv4Addr::new(172, 16, 0, 1),
];

pub fn lan_ip() -> ApiResult<IpAddr> {
    let route_to = |target: Ipv4Addr| {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((target, 9)).ok()?;
        let ip = socket.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
    };
    ROUTE_PROBES.into_iter().find_map(route_to).ok_or_else(|| {
        ApiError::new(
            ErrorKind::Network,
            "This computer is not on a network. Connect it to the same Wi-Fi as the phone.",
        )
    })
}

pub fn bind(preferred_port: u16) -> ApiResult<TcpListener> {
    let on = |port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port));
    on(preferred_port).or_else(|_| on(0)).map_err(|_| cannot_listen())
}

pub fn port_of(listener: &TcpListener) -> ApiResult<u16> {
    Ok(listener.local_addr().map_err(|_| cannot_listen())?.port())
}

pub fn cannot_listen() -> ApiError {
    ApiError::new(ErrorKind::Network, "Phone scanning could not start. Restart the app and try again.")
}
