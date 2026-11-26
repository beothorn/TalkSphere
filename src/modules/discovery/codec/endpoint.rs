//! Canonical network endpoints of address records (CR2SE Discovery section 4).
//!
//! Callers: the address-record codec and node composition, which builds its own endpoints from its listening address.
//! An endpoint is `u8(kind) || u16be(address length) || address || u16be(port)`; IPv4 and IPv6 are their exact network-order
//! bytes and a DNS name is its lowercase ASCII A-label form without a trailing dot. Textual IP spellings never appear in a
//! record. An endpoint is only a place to try a TCP connection: the peer must still prove its identity after connecting.
use crate::modules::discovery::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Kind byte of an IPv4 address.
pub const KIND_IPV4: u8 = 0x00;
/// Kind byte of an IPv6 address.
pub const KIND_IPV6: u8 = 0x01;
/// Kind byte of a DNS name.
pub const KIND_DNS: u8 = 0x02;
/// Longest DNS name in bytes.
pub const MAXIMUM_DNS_BYTES: usize = 253;
/// Longest DNS label in bytes.
pub const MAXIMUM_LABEL_BYTES: usize = 63;

/// The address part of an endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Address {
    /// Four network-order IPv4 bytes.
    Ipv4([u8; 4]),
    /// Sixteen network-order IPv6 bytes.
    Ipv6([u8; 16]),
    /// A validated lowercase ASCII DNS name.
    Dns(String),
}

/// One place at which a TCP connection may be attempted.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Endpoint {
    address: Address,
    port: u16,
}

impl Endpoint {
    /// Build an endpoint from an address and a TCP port.
    /// # Errors
    /// `Invalid` for port zero or a DNS name that is not a lowercase A-label name within the length rules.
    pub fn new(address: Address, port: u16) -> Result<Self, Error> {
        tracing::trace!("Validating a Discovery network endpoint");
        if port == 0 {
            return Err(Error::Invalid);
        }
        if let Address::Dns(name) = &address {
            validate_dns(name.as_bytes())?;
        }
        Ok(Self { address, port })
    }

    /// The endpoint of a socket address (IPv4 or IPv6).
    /// # Errors
    /// `Invalid` for port zero.
    pub fn from_socket(address: SocketAddr) -> Result<Self, Error> {
        tracing::trace!("Building a Discovery endpoint from a socket address");
        let ip = match address.ip() {
            IpAddr::V4(v4) => Address::Ipv4(v4.octets()),
            IpAddr::V6(v6) => Address::Ipv6(v6.octets()),
        };
        Self::new(ip, address.port())
    }

    /// The address part.
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// The TCP port, in `1 ..= 65535`.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The socket address to dial, or `None` for a DNS name, whose resolution is a local, resource-bounded concern.
    pub fn socket(&self) -> Option<SocketAddr> {
        match &self.address {
            Address::Ipv4(bytes) => Some(SocketAddr::new(Ipv4Addr::from(*bytes).into(), self.port)),
            Address::Ipv6(bytes) => Some(SocketAddr::new(Ipv6Addr::from(*bytes).into(), self.port)),
            Address::Dns(_) => None,
        }
    }

    /// The exact canonical bytes.
    pub fn canonical(&self) -> Vec<u8> {
        let (kind, address): (u8, &[u8]) = match &self.address {
            Address::Ipv4(bytes) => (KIND_IPV4, bytes),
            Address::Ipv6(bytes) => (KIND_IPV6, bytes),
            Address::Dns(name) => (KIND_DNS, name.as_bytes()),
        };
        let mut bytes = Vec::with_capacity(5 + address.len());
        bytes.push(kind);
        // Every address is at most 253 bytes, so its length always fits the u16 field.
        bytes.extend_from_slice(&(address.len() as u16).to_be_bytes());
        bytes.extend_from_slice(address);
        bytes.extend_from_slice(&self.port.to_be_bytes());
        bytes
    }

    /// Read one canonical endpoint from the start of `bytes`, returning it and the number of bytes consumed.
    /// # Errors
    /// `Invalid` for truncated input, an unknown kind, a wrong IP length, an invalid DNS name or port zero.
    pub fn decode_prefix(bytes: &[u8]) -> Result<(Self, usize), Error> {
        tracing::trace!("Decoding one canonical Discovery endpoint");
        let [kind, high, low, rest @ ..] = bytes else {
            return Err(Error::Invalid);
        };
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        // The declared length is checked against the bytes present before anything is allocated.
        if rest.len() < length + 2 {
            return Err(Error::Invalid);
        }
        let (raw, tail) = rest.split_at(length);
        let address = match *kind {
            KIND_IPV4 => Address::Ipv4(raw.try_into().map_err(|_| Error::Invalid)?),
            KIND_IPV6 => Address::Ipv6(raw.try_into().map_err(|_| Error::Invalid)?),
            KIND_DNS => {
                validate_dns(raw)?;
                Address::Dns(String::from_utf8(raw.to_vec()).map_err(|_| Error::Invalid)?)
            }
            _ => return Err(Error::Invalid),
        };
        let port = u16::from_be_bytes([tail[0], tail[1]]);
        Ok((Self::new(address, port)?, 3 + length + 2))
    }
}

// A DNS name as section 4 requires: 1 to 253 bytes of dot-separated labels of 1 to 63 bytes, each of lowercase letters,
// digits and hyphens, never starting or ending with a hyphen. A trailing dot leaves an empty last label and is rejected.
fn validate_dns(name: &[u8]) -> Result<(), Error> {
    if name.is_empty() || name.len() > MAXIMUM_DNS_BYTES {
        return Err(Error::Invalid);
    }
    let valid_label = |label: &[u8]| {
        (1..=MAXIMUM_LABEL_BYTES).contains(&label.len())
            && label.first() != Some(&b'-')
            && label.last() != Some(&b'-')
            && label
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    };
    if name.split(|b| *b == b'.').all(valid_label) {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}

/// Encode endpoints in the canonical order: ascending unsigned order of their complete canonical bytes.
/// # Errors
/// `Invalid` for an empty set, duplicates or more than 65535 endpoints.
pub fn canonical_set(endpoints: &[Endpoint]) -> Result<Vec<Vec<u8>>, Error> {
    tracing::trace!("Ordering Discovery endpoints canonically");
    let mut encoded: Vec<Vec<u8>> = endpoints.iter().map(Endpoint::canonical).collect();
    encoded.sort();
    let unique = encoded.windows(2).all(|pair| pair[0] < pair[1]);
    if encoded.is_empty() || encoded.len() > usize::from(u16::MAX) || !unique {
        return Err(Error::Invalid);
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Decode a complete canonical endpoint and require that nothing follows it.
    fn decode(bytes: &[u8]) -> Result<Endpoint, Error> {
        let (endpoint, used) = Endpoint::decode_prefix(bytes)?;
        if used != bytes.len() {
            return Err(Error::Invalid);
        }
        Ok(endpoint)
    }

    // The specification's endpoint example: IPv4 192.0.2.1, TCP port 8042.
    #[test]
    fn the_vector_endpoint_is_exact() {
        let endpoint = Endpoint::new(Address::Ipv4([192, 0, 2, 1]), 8042).unwrap();
        assert_eq!(
            crate::modules::messaging::file_io::hex(&endpoint.canonical()),
            "000004c00002011f6a"
        );
        assert_eq!(decode(&endpoint.canonical()), Ok(endpoint.clone()));
        assert_eq!(endpoint.socket(), Some("192.0.2.1:8042".parse().unwrap()));
    }

    // DI-02 happy path: IPv4, IPv6 and DNS endpoints with ports 1 and 65535 round trip with binary lengths 4 and 16.
    #[test]
    fn every_address_kind_round_trips() {
        let endpoints = [
            Endpoint::new(Address::Ipv4([10, 0, 0, 1]), 1).unwrap(),
            Endpoint::from_socket("[2001:db8::1]:65535".parse().unwrap()).unwrap(),
            Endpoint::new(Address::Dns("node-1.example.org".into()), 443).unwrap(),
        ];
        for endpoint in &endpoints {
            assert_eq!(decode(&endpoint.canonical()).as_ref(), Ok(endpoint));
        }
        assert_eq!(endpoints[0].canonical()[1..3], [0, 4]);
        assert_eq!(endpoints[1].canonical()[1..3], [0, 16]);
        assert_eq!(endpoints[2].socket(), None);
        assert_eq!(endpoints[1].port(), 65_535);
    }

    // DI-02 rejections: port zero, wrong IP lengths, unknown kinds, invalid DNS names and truncation.
    #[test]
    fn invalid_endpoints_are_rejected() {
        let dns = |name: &str| Endpoint::new(Address::Dns(name.into()), 80);
        for name in [
            "Example.org",
            "example.org.",
            "a..b",
            "",
            "-a.org",
            "a-.org",
            "a_b.org",
            &"a".repeat(64),
            &format!(
                "{}.{}.{}.{}",
                "a".repeat(63),
                "b".repeat(63),
                "c".repeat(63),
                "d".repeat(62)
            ),
        ] {
            assert_eq!(dns(name), Err(Error::Invalid), "{name}");
        }
        assert!(dns(&"a".repeat(63)).is_ok());
        let longest = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(61)
        );
        assert_eq!(longest.len(), 253);
        assert!(dns(&longest).is_ok());
        assert_eq!(
            Endpoint::new(Address::Ipv4([1, 2, 3, 4]), 0),
            Err(Error::Invalid)
        );
        for bytes in [
            &[0x00, 0x00, 0x05, 1, 2, 3, 4, 5, 0, 1][..],
            &[0x01, 0x00, 0x04, 1, 2, 3, 4, 0, 1],
            &[0x03, 0x00, 0x04, 1, 2, 3, 4, 0, 1],
            &[0x00, 0x00, 0x04, 1, 2, 3, 4, 0, 0],
            &[0x00, 0x00, 0x04, 1, 2, 3, 4, 0],
            &[0x02, 0x00, 0x02, b'A', b'b', 0, 1],
            &[0x00, 0x00],
        ] {
            assert_eq!(decode(bytes), Err(Error::Invalid));
        }
        // Extra bytes after one endpoint are not part of it.
        let mut extra = Endpoint::new(Address::Ipv4([1, 2, 3, 4]), 9)
            .unwrap()
            .canonical();
        extra.push(0);
        assert_eq!(decode(&extra), Err(Error::Invalid));
    }

    // The canonical order compares complete canonical bytes, so kinds sort first, then lengths, then addresses and ports.
    #[test]
    fn endpoint_sets_are_sorted_and_unique() {
        let v4 = Endpoint::new(Address::Ipv4([9, 9, 9, 9]), 2).unwrap();
        let v4_low_port = Endpoint::new(Address::Ipv4([9, 9, 9, 9]), 1).unwrap();
        let dns = Endpoint::new(Address::Dns("a".into()), 1).unwrap();
        let v6 = Endpoint::new(Address::Ipv6([0; 16]), 1).unwrap();
        let set =
            canonical_set(&[dns.clone(), v6.clone(), v4.clone(), v4_low_port.clone()]).unwrap();
        assert_eq!(
            set,
            vec![
                v4_low_port.canonical(),
                v4.canonical(),
                v6.canonical(),
                dns.canonical()
            ]
        );
        assert_eq!(canonical_set(&[v4.clone(), v4]), Err(Error::Invalid));
        assert_eq!(canonical_set(&[]), Err(Error::Invalid));
    }
}
