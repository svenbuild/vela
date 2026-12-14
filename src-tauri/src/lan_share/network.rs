// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};

use super::types::{HTTPS_DEFAULT_PORT, HTTP_DEFAULT_PORT, PORT_RANGE_END, PORT_RANGE_START};

/// The LAN address for the links: the one of the network card with the default route, so a
/// VirtualBox, VPN or other virtual adapter is not picked. Falls back to the best private address.
pub(super) fn get_local_ipv4() -> Result<Ipv4Addr, String> {
    if cfg!(test) {
        return Ok(Ipv4Addr::LOCALHOST);
    }

    if let Some(ip) = default_route_ipv4().filter(is_private_lan_ip) {
        return Ok(ip);
    }

    let interfaces = local_ip_address::list_afinet_netifas()
        .map_err(|err| format!("Failed to enumerate network interfaces: {err}"))?;

    let mut best_ip: Option<Ipv4Addr> = None;
    let mut best_priority: u8 = 0;

    for (_name, ip) in &interfaces {
        if let IpAddr::V4(ipv4) = ip {
            if ipv4.is_loopback() || ipv4.is_link_local() || ipv4.is_unspecified() {
                continue;
            }

            if !is_private_lan_ip(ipv4) {
                continue;
            }

            let priority = lan_ip_priority(ipv4);
            if priority > best_priority {
                best_priority = priority;
                best_ip = Some(*ipv4);
            }
        }
    }

    best_ip.ok_or_else(|| {
        "No suitable LAN IPv4 address found. Make sure you are connected to a local network.".into()
    })
}

/// Connecting a UDP socket sends nothing; the system only picks the route and its local address.
fn default_route_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 53)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

fn is_private_lan_ip(ip: &Ipv4Addr) -> bool {
    let octets = ip.octets();
    matches!(octets, [192, 168, ..] | [10, ..] | [172, 16..=31, ..])
}

fn lan_ip_priority(ip: &Ipv4Addr) -> u8 {
    let octets = ip.octets();
    match octets {
        [192, 168, ..] => 3,
        [10, ..] => 2,
        [172, 16..=31, ..] => 2,
        _ => 0,
    }
}

/// Binds the preferred port, or the first free one of the range, and keeps the socket, so no
/// other program can take the port between the check and the server start.
pub(super) fn bind_available_port(
    preferred: u16,
    exclude: &[u16],
) -> Result<(TcpListener, u16), String> {
    // Tests must never expose the fixture files to the LAN or request firewall access.
    let address = if cfg!(test) {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    let bind = |port: u16| {
        let listener = TcpListener::bind((address, port)).ok()?;
        listener.set_nonblocking(true).ok()?;
        let bound_port = listener.local_addr().ok()?.port();
        Some((listener, bound_port))
    };
    if cfg!(test) {
        return bind(0).ok_or_else(|| "Cannot bind a loopback port".into());
    }
    std::iter::once(preferred)
        .chain(PORT_RANGE_START..=PORT_RANGE_END)
        .filter(|port| !exclude.contains(port))
        .find_map(bind)
        .ok_or_else(|| "No available port found".into())
}

pub(super) fn format_http_url(host: &str, port: u16) -> String {
    if port == HTTP_DEFAULT_PORT {
        format!("http://{host}")
    } else {
        format!("http://{host}:{port}")
    }
}

pub(super) fn format_https_url(host: &str, port: u16) -> String {
    if port == HTTPS_DEFAULT_PORT {
        format!("https://{host}")
    } else {
        format!("https://{host}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    #[test]
    fn test_links_and_both_listeners_stay_on_loopback() {
        assert_eq!(get_local_ipv4().unwrap(), Ipv4Addr::LOCALHOST);
        let (http, port) = bind_available_port(HTTP_DEFAULT_PORT, &[]).unwrap();
        let (https, secure_port) = bind_available_port(HTTPS_DEFAULT_PORT, &[port]).unwrap();
        assert_ne!(port, secure_port);
        for (listener, port) in [(http, port), (https, secure_port)] {
            assert_eq!(
                listener.local_addr().unwrap(),
                SocketAddr::from((Ipv4Addr::LOCALHOST, port))
            );
        }
    }
}
