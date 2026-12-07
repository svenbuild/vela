// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::net::{IpAddr, Ipv4Addr};

use axum_server::tls_rustls::RustlsConfig;

/// A new self-signed certificate for `<host_name>.local` and the LAN address.
fn self_signed_der(ip: Ipv4Addr, host_name: &str) -> Result<(Vec<Vec<u8>>, Vec<u8>), String> {
    let mut params = rcgen::CertificateParams::new(vec![format!("{host_name}.local")])
        .map_err(|err| format!("Failed to create cert params: {err}"))?;

    params
        .subject_alt_names
        .push(rcgen::SanType::IpAddress(IpAddr::V4(ip)));

    let key_pair =
        rcgen::KeyPair::generate().map_err(|err| format!("Failed to generate key pair: {err}"))?;

    let cert = params
        .self_signed(&key_pair)
        .map_err(|err| format!("Failed to generate self-signed cert: {err}"))?;

    Ok((vec![cert.der().to_vec()], key_pair.serialize_der()))
}

pub(super) async fn generate_self_signed_tls(
    ip: Ipv4Addr,
    host_name: &str,
) -> Result<RustlsConfig, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (cert, key) = self_signed_der(ip, host_name)?;
    RustlsConfig::from_der(cert, key)
        .await
        .map_err(|err| format!("Failed to create TLS config: {err}"))
}

/// Swaps the certificate of the running HTTPS server, for a new host name.
pub(super) async fn reload_self_signed_tls(
    config: &RustlsConfig,
    ip: Ipv4Addr,
    host_name: &str,
) -> Result<(), String> {
    let (cert, key) = self_signed_der(ip, host_name)?;
    config
        .reload_from_der(cert, key)
        .await
        .map_err(|err| format!("Failed to reload TLS config: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_certificate_names_the_host() {
        let (cert, _) = self_signed_der(Ipv4Addr::new(192, 168, 1, 5), "office-pc").unwrap();
        assert!(cert[0]
            .windows("office-pc.local".len())
            .any(|bytes| bytes == b"office-pc.local"));
    }
}
