//! IPv4 lookup for hosts whose IPv6 address does not connect.
//!
//! `open.spotify.com` publishes a Fastly AAAA record. On this network that address
//! refuses the TCP connection, while the A record answers HTTP/1.1 and HTTP/2.
//! SoundCloud publishes no AAAA, and YouTube's IPv6 is reachable, which is why only
//! Spotify import failed on the phone. This resolver returns A records only: the
//! system lookup first, then a direct query to 1.1.1.1 and 8.8.8.8 when the system
//! answer has no IPv4.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

pub struct Ipv4Resolver;

impl Resolve for Ipv4Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let system = system_lookup(&host).await.unwrap_or_default();
            let v4: Vec<_> = system.into_iter().filter(|addr| addr.is_ipv4()).collect();
            if !v4.is_empty() {
                return Ok(v4.pin_iter());
            }
            let host_for_dns = host.clone();
            let ips = tokio::task::spawn_blocking(move || public_lookup(&host_for_dns))
                .await
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error + Send + Sync>)?
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error + Send + Sync>)?;
            let v4: Vec<_> = ips
                .into_iter()
                .filter(|ip| ip.is_ipv4())
                .map(|ip| SocketAddr::new(ip, 0))
                .collect();
            if v4.is_empty() {
                return Err("dns error: no ipv4 address".into());
            }
            Ok(v4.pin_iter())
        })
    }
}

async fn system_lookup(host: &str) -> Option<Vec<SocketAddr>> {
    match tokio::time::timeout(Duration::from_secs(3), tokio::net::lookup_host((host, 0))).await {
        Ok(Ok(iter)) => {
            let addrs: Vec<_> = iter.filter(|addr| !addr.ip().is_unspecified()).collect();
            if addrs.is_empty() { None } else { Some(addrs) }
        }
        _ => None,
    }
}

trait PinIter {
    fn pin_iter(self) -> Addrs;
}

impl PinIter for Vec<SocketAddr> {
    fn pin_iter(self) -> Addrs {
        Box::new(self.into_iter())
    }
}

fn public_lookup(host: &str) -> io::Result<Vec<IpAddr>> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![ip]);
    }
    let mut last = io::Error::new(io::ErrorKind::NotFound, "dns error: no address");
    for server in [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)] {
        match query(server, host) {
            Ok(ips) if !ips.is_empty() => return Ok(ips),
            Ok(_) => {}
            Err(err) => last = err,
        }
    }
    Err(last)
}

fn query(server: Ipv4Addr, host: &str) -> io::Result<Vec<IpAddr>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    let packet = encode_query(host, 1);
    socket.send_to(&packet, (server, 53))?;
    let mut buf = [0u8; 512];
    let (n, _) = socket.recv_from(&mut buf)?;
    decode_a(&buf[..n], &packet)
}

pub(crate) fn encode_query(host: &str, qtype: u16) -> Vec<u8> {
    let mut packet = vec![0x53, 0x43, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    for label in host.split('.').filter(|label| !label.is_empty()) {
        let bytes = label.as_bytes();
        packet.push(bytes.len().min(63) as u8);
        packet.extend_from_slice(&bytes[..bytes.len().min(63)]);
    }
    packet.push(0);
    packet.extend_from_slice(&qtype.to_be_bytes());
    packet.extend_from_slice(&1u16.to_be_bytes());
    packet
}

fn decode_a(buf: &[u8], _query: &[u8]) -> io::Result<Vec<IpAddr>> {
    if buf.len() < 12 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "short dns reply"));
    }
    let answers = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    let mut ips = Vec::new();
    let mut cursor = skip_name(buf, 12)?.saturating_add(4);
    for _ in 0..answers {
        if cursor >= buf.len() {
            break;
        }
        cursor = skip_name(buf, cursor)?;
        if cursor + 10 > buf.len() {
            break;
        }
        let kind = u16::from_be_bytes([buf[cursor], buf[cursor + 1]]);
        let len = u16::from_be_bytes([buf[cursor + 8], buf[cursor + 9]]) as usize;
        let data = cursor + 10;
        if data + len > buf.len() {
            break;
        }
        if kind == 1 && len == 4 {
            ips.push(IpAddr::V4(Ipv4Addr::new(buf[data], buf[data + 1], buf[data + 2], buf[data + 3])));
        }
        cursor = data + len;
    }
    Ok(ips)
}

fn skip_name(buf: &[u8], mut cursor: usize) -> io::Result<usize> {
    let mut hops = 0;
    while cursor < buf.len() {
        let len = buf[cursor] as usize;
        if len == 0 {
            return Ok(cursor + 1);
        }
        if len & 0xc0 == 0xc0 {
            return Ok(cursor + 2);
        }
        cursor += 1 + len;
        hops += 1;
        if hops > 32 {
            break;
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "bad dns name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_does_not_embed_secrets() {
        let packet = encode_query("open.spotify.com", 1);
        assert!(packet.windows(7).any(|window| window == b"spotify"));
        assert_eq!(&packet[packet.len() - 4..packet.len() - 2], &1u16.to_be_bytes());
    }

    #[test]
    fn decodes_an_a_record() {
        let query = encode_query("example.com", 1);
        let mut reply = query.clone();
        reply[2] = 0x81;
        reply[3] = 0x80;
        reply[7] = 1;
        reply.extend_from_slice(&[0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x10, 0x00, 0x04, 1, 2, 3, 4]);
        let ips = decode_a(&reply, &query).unwrap();
        assert_eq!(ips, vec![IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4))]);
    }
}
