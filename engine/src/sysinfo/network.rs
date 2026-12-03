//! # Network adapters
//!
//! Windows describes every network adapter with one function, `GetAdaptersAddresses`. It fills a
//! block of memory with C structs that point to each other: a **linked list** of adapters, and
//! for each adapter more linked lists of addresses, gateways and DNS servers. (Like Java's
//! `LinkedList` with the `next` references showing.) This file walks those lists and copies what
//! we need into plain Rust [`Adapter`] values, so nothing else has to touch pointers.
//!
//! This file has the most pointer work in the project. `docs/guide/03-pointers-strings-structs.md`
//! explains raw pointers, `*p` (dereferencing: "follow the pointer") and `p.add(n)` (pointer
//! arithmetic: "n bytes further on").

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_PPP,
    IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IF_TYPE_WWANPP, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKET_ADDRESS};

/// The second kind of mobile-broadband adapter (Windows' headers call it `IF_TYPE_WWANPP2`).
const IF_TYPE_WWANPP2: u32 = 244;

/// Words in an adapter's name or description that mean "virtual": made by Hyper-V, VPNs,
/// Docker and the like, rather than a real network card. Plain "Hyper-V" is deliberately not
/// here: inside a virtual machine, the "Microsoft Hyper-V Network Adapter" *is* the real one.
const VIRTUAL_HINTS: &[&str] = &[
    "hyper-v virtual",
    "vethernet",
    "vmware",
    "virtualbox",
    "wsl",
    "virtual adapter",
    "virtual ethernet",
    "bluetooth",
    "loopback",
    "tap-",
    "npcap",
    "zerotier",
    "docker",
    "tailscale",
];

/// One network adapter, copied out of Windows' structs into plain Rust values.
#[derive(Default)]
pub struct Adapter {
    /// The name shown in Windows' settings, like "Wi-Fi" or "Ethernet 2".
    name: String,
    /// The hardware's name, like "Intel(R) Wi-Fi 6E AX211 160MHz".
    description: String,
    /// The hardware address, like `3C-22-FB-12-34-56`.
    mac: String,
    /// "Ethernet", "Wi-Fi", ...
    kind: &'static str,
    /// Bits per second (the faster of sending and receiving).
    speed: u64,
    ipv4: Vec<String>,
    ipv6: Vec<String>,
    /// One subnet mask per IPv4 address, like `255.255.255.0`.
    masks: Vec<String>,
    gateways: Vec<String>,
    dns: Vec<String>,
    dhcp: Vec<String>,
}

/// The value of a network token, or `None` if `name` isn't one.
///
/// `adapters` is the caller's cache: `None` until the first network token, then the list. Taking
/// it as `&mut Option<...>` lets us fill it in here, the first time it's needed.
pub fn value(
    name: &str,
    adapters: &mut Option<Vec<Adapter>>,
    hide_virtual: bool,
) -> Option<String> {
    // First choose what to take from each adapter. Each `|a| ...` is a closure (like a Java
    // lambda `a -> ...`); `fn(&Adapter) -> Vec<String>` is the type they all share.
    let pick: fn(&Adapter) -> Vec<String> = match name {
        "ipv4" => |a| {
            a.ipv4
                .iter()
                .map(|ip| format!("{ip} ({})", a.name))
                .collect()
        },
        "ipv6" => |a| {
            a.ipv6
                .iter()
                .map(|ip| format!("{ip} ({})", a.name))
                .collect()
        },
        "subnet" => |a| a.masks.clone(),
        "gateway" => |a| a.gateways.clone(),
        "dns" => |a| a.dns.clone(),
        "dhcpserver" => |a| a.dhcp.clone(),
        "mac" => |a| {
            if a.mac.is_empty() {
                vec![]
            } else {
                vec![format!("{} ({})", a.mac, a.name)]
            }
        },
        "networkcard" => |a| vec![a.description.clone()],
        "networkspeed" => |a| vec![format!("{} ({})", format_speed(a.speed), a.name)],
        "networktype" => |a| vec![format!("{} ({})", a.kind, a.name)],
        _ => return None,
    };
    // Then read the adapters, unless an earlier token already did.
    let list = adapters.get_or_insert_with(|| read_adapters(hide_virtual));
    Some(lines(list, pick))
}

/// Asks `pick` for the lines of each adapter, then joins them one per line, skipping blanks and
/// repeats (two adapters often share a DNS server).
fn lines(adapters: &[Adapter], pick: impl Fn(&Adapter) -> Vec<String>) -> String {
    let mut seen = Vec::<String>::new();
    for adapter in adapters {
        for line in pick(adapter) {
            if !line.trim().is_empty() && !seen.contains(&line) {
                seen.push(line);
            }
        }
    }
    seen.join("\n")
}

/// "1 Gbps", "2.5 Gbps", "100 Mbps" or "unknown".
fn format_speed(bits_per_second: u64) -> String {
    if bits_per_second == 0 || bits_per_second == u64::MAX {
        "unknown".into()
    } else if bits_per_second >= 1_000_000_000 {
        format!(
            "{} Gbps",
            (bits_per_second as f64 / 1e9 * 10.0).round() / 10.0
        )
    } else {
        format!("{} Mbps", bits_per_second / 1_000_000)
    }
}

/// Reads all adapters that are connected and have an address. The one with a default gateway
/// (the one your internet traffic uses) comes first.
fn read_adapters(hide_virtual: bool) -> Vec<Adapter> {
    let Some(buffer) = adapter_buffer() else {
        return Vec::new();
    };
    let mut real = Vec::new();
    let mut virtual_ones = Vec::new();

    // Walk the linked list. `node` is a raw pointer to the current adapter's struct;
    // the last adapter's `Next` is null (like `next == null` in Java).
    let mut node = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !node.is_null() {
        // SAFETY: `node` points into `buffer`, which Windows filled and which is still alive.
        // `&*node` means "follow the pointer, and borrow what's there".
        let raw = unsafe { &*node };
        node = raw.Next;
        if let Some((adapter, is_virtual)) = to_adapter(raw, hide_virtual) {
            if is_virtual {
                virtual_ones.push(adapter)
            } else {
                real.push(adapter)
            }
        }
    }

    // If everything looked virtual (inside a virtual machine, say), show those rather than nothing.
    if real.is_empty() {
        real = virtual_ones;
    }
    real.sort_by_key(|a| (a.gateways.is_empty(), a.name.to_lowercase()));
    real
}

/// Calls `GetAdaptersAddresses` and returns the memory it filled in.
///
/// We don't know in advance how much memory is needed. So we offer 32 KB; if that's too small
/// Windows answers `ERROR_BUFFER_OVERFLOW` and sets `size` to what it needs, and we try again.
/// The buffer is made of `u64`s rather than bytes so that it starts on an 8-byte boundary, which
/// the structs inside require.
fn adapter_buffer() -> Option<Vec<u64>> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 32 * 1024u32;
    loop {
        let mut buffer = vec![0u64; size as usize / 8 + 1];
        // SAFETY: `buffer` holds at least `size` bytes, and Windows writes at most `size` bytes.
        let result = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            )
        };
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue; // `size` now holds the size Windows needs
        }
        return (result == NO_ERROR.0).then_some(buffer);
    }
}

/// Copies one adapter out of Windows' struct. Returns `None` for adapters we don't show (not
/// connected, loopback, tunnels, or no address). The `bool` says whether it looks virtual.
fn to_adapter(raw: &IP_ADAPTER_ADDRESSES_LH, hide_virtual: bool) -> Option<(Adapter, bool)> {
    if raw.OperStatus != IfOperStatusUp
        || raw.IfType == IF_TYPE_SOFTWARE_LOOPBACK
        || raw.IfType == IF_TYPE_TUNNEL
    {
        return None;
    }
    // SAFETY: both are valid C strings inside the buffer; `to_string` copies them.
    let name = unsafe { raw.FriendlyName.to_string() }.unwrap_or_default();
    let description = unsafe { raw.Description.to_string() }.unwrap_or_default();
    let (name_lower, description_lower) = (name.to_lowercase(), description.to_lowercase());
    let is_virtual = hide_virtual
        && VIRTUAL_HINTS
            .iter()
            .any(|h| name_lower.contains(h) || description_lower.contains(h));

    let mac_length = (raw.PhysicalAddressLength as usize).min(8);
    let mut adapter = Adapter {
        mac: raw.PhysicalAddress[..mac_length]
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join("-"),
        kind: match raw.IfType {
            IF_TYPE_ETHERNET_CSMACD => "Ethernet",
            IF_TYPE_IEEE80211 => "Wi-Fi",
            IF_TYPE_WWANPP | IF_TYPE_WWANPP2 => "Mobile broadband",
            IF_TYPE_PPP => "PPP / VPN",
            _ => "Other",
        },
        speed: raw.TransmitLinkSpeed.max(raw.ReceiveLinkSpeed),
        name,
        description,
        ..Default::default()
    };

    // SAFETY (all three loops): each list lives inside the same buffer as `raw`. We follow `Next`
    // until it's null, exactly as Windows documents.
    let mut address = raw.FirstUnicastAddress;
    while !address.is_null() {
        let entry = unsafe { &*address };
        match read_ip(&entry.Address) {
            Some(IpAddr::V4(ip)) if !ip.is_link_local() => {
                adapter.ipv4.push(ip.to_string());
                adapter.masks.push(subnet_mask(entry.OnLinkPrefixLength));
            }
            Some(IpAddr::V6(ip)) if !is_link_local_v6(&ip) => adapter.ipv6.push(ip.to_string()),
            _ => {}
        }
        address = entry.Next;
    }
    if adapter.ipv4.is_empty() && adapter.ipv6.is_empty() {
        return None;
    }

    let mut gateway = raw.FirstGatewayAddress;
    while !gateway.is_null() {
        let entry = unsafe { &*gateway };
        if let Some(ip) = read_ip(&entry.Address)
            && !ip.is_unspecified()
            && !matches!(ip, IpAddr::V6(v6) if is_link_local_v6(&v6))
        {
            adapter.gateways.push(ip.to_string());
        }
        gateway = entry.Next;
    }

    let mut dns = raw.FirstDnsServerAddress;
    while !dns.is_null() {
        let entry = unsafe { &*dns };
        if let Some(IpAddr::V4(ip)) = read_ip(&entry.Address) {
            adapter.dns.push(ip.to_string());
        }
        dns = entry.Next;
    }

    if let Some(ip) = read_ip(&raw.Dhcpv4Server)
        && !ip.is_unspecified()
    {
        adapter.dhcp.push(ip.to_string());
    }
    Some((adapter, is_virtual))
}

/// Reads an IP address out of a Windows `SOCKET_ADDRESS`.
///
/// A `SOCKET_ADDRESS` holds a pointer to some bytes and their length. The first two bytes say
/// which kind of address follows. The layout is fixed by the C headers:
///
/// ```text
/// IPv4 (sockaddr_in):  [family: 2 bytes][port: 2][address: 4 bytes] ...
/// IPv6 (sockaddr_in6): [family: 2 bytes][port: 2][flow info: 4][address: 16 bytes] ...
/// ```
fn read_ip(socket_address: &SOCKET_ADDRESS) -> Option<IpAddr> {
    let length = socket_address.iSockaddrLength;
    let p = socket_address.lpSockaddr as *const u8;
    if p.is_null() {
        return None;
    }
    // SAFETY: Windows says `p` points to `length` valid bytes, and we check the length before
    // reading. `*p.add(4)` means "the byte 4 places after `p`".
    unsafe {
        let family = u16::from_ne_bytes([*p, *p.add(1)]);
        if family == AF_INET.0 && length >= 8 {
            let ip = Ipv4Addr::new(*p.add(4), *p.add(5), *p.add(6), *p.add(7));
            Some(IpAddr::V4(ip))
        } else if family == AF_INET6.0 && length >= 24 {
            let mut bytes = [0u8; 16];
            std::ptr::copy_nonoverlapping(p.add(8), bytes.as_mut_ptr(), 16);
            Some(IpAddr::V6(Ipv6Addr::from(bytes)))
        } else {
            None
        }
    }
}

/// `fe80::...` addresses only work on the local cable or Wi-Fi, so we don't show them.
/// (The first 10 bits are `1111111010`.)
fn is_link_local_v6(ip: &Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xffc0) == 0xfe80
}

/// A prefix length like 24 as a mask like `255.255.255.0`: `prefix` one-bits, then zeros.
fn subnet_mask(prefix: u8) -> String {
    let bits: u32 = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix.min(32) as u32)
    };
    Ipv4Addr::from(bits).to_string()
}
