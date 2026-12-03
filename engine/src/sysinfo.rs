//! Gathers the values behind every {Token}. Values are computed lazily and cached for one render pass.

use crate::template::Source;
use crate::win::{self, reg, string_from_utf16, to_hstring};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::NetManagement::*;
use windows::Win32::Networking::WinSock::{AF_UNSPEC, SOCKET_ADDRESS};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Variant::*;
use windows::Win32::System::WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE};
use windows::Win32::System::Wmi::*;
use windows_core::{BSTR, PCWSTR, PWSTR};

pub const TOKENS: &[(&str, &str)] = &[
    ("ComputerName", "Computer name"),
    ("UserName", "Signed-in user"),
    ("Domain", "Logon domain"),
    ("MachineDomain", "Domain or workgroup the PC is joined to"),
    ("DnsDomain", "DNS domain"),
    ("LogonServer", "Logon server"),
    ("OS", "Windows edition"),
    ("OSVersion", "Version and build"),
    ("OSBuild", "Build number"),
    ("ServicePack", "Service pack (old Windows only)"),
    ("SystemType", "Workstation, Server or Domain Controller"),
    ("Architecture", "64-bit / 32-bit / ARM64"),
    ("BootTime", "Boot time"),
    ("Uptime", "Time since boot"),
    ("CPU", "Processor"),
    ("Cores", "Logical processors"),
    ("Memory", "Installed memory"),
    ("FreeMemory", "Available memory"),
    ("Disks", "Fixed disks with free space"),
    ("Volumes", "All volumes incl. removable, network and optical"),
    ("IPv4", "IPv4 addresses"),
    ("IPv6", "IPv6 addresses"),
    ("Subnet", "Subnet masks"),
    ("Gateway", "Default gateways"),
    ("DNS", "DNS servers"),
    ("DhcpServer", "DHCP servers"),
    ("MAC", "MAC addresses"),
    ("NetworkCard", "Network adapter names"),
    ("NetworkSpeed", "Link speeds"),
    ("NetworkType", "Ethernet / Wi-Fi / Mobile..."),
    ("Manufacturer", "PC manufacturer"),
    ("Model", "PC model"),
    ("Serial", "Serial number"),
    ("BIOS", "BIOS version and date"),
    ("IEVersion", "Internet Explorer / MSHTML version"),
    ("TimeZone", "Time zone"),
    ("Timestamp", "Time of this render"),
];

pub const CUSTOM: &[(&str, &str)] = &[
    ("{env:NAME}", "Environment variable"),
    ("{reg:HKLM\\Path\\To\\Key\\ValueName}", "Registry value (HKLM, HKCU, HKU, HKCR)"),
    ("{wmi:Win32_Class.Property}", "WMI property of every instance"),
    (
        "{wmiq:SELECT Prop FROM Class WHERE ...}",
        "Full WMI query; prefix 'namespace|' for other namespaces",
    ),
    ("{file:C:\\path\\file.txt}", "Contents of a text file"),
    ("{fileversion:C:\\path\\app.exe}", "File version"),
    ("{filetime:C:\\path\\file}", "File last-modified time"),
    (
        "{script:C:\\path\\script.ps1}",
        "Output of a .ps1, .vbs, .js, .cmd or .bat script (10 s limit)",
    ),
];

pub struct SysInfo {
    hide_virtual: bool,
    cache: HashMap<String, String>,
    nics: Option<Vec<Nic>>,
    wmi: Option<Option<IWbemServices>>,
}

#[derive(Default)]
struct Nic {
    name: String,
    description: String,
    mac: String,
    kind: &'static str,
    speed: u64,
    v4: Vec<String>,
    v6: Vec<String>,
    masks: Vec<String>,
    gateways: Vec<String>,
    dns: Vec<String>,
    dhcp: Vec<String>,
}

impl SysInfo {
    pub fn new(hide_virtual_adapters: bool) -> Self {
        Self {
            hide_virtual: hide_virtual_adapters,
            cache: HashMap::new(),
            nics: None,
            wmi: None,
        }
    }

    fn compute(&mut self, token: &str) -> Option<String> {
        if let Some((kind, arg)) = token.split_once(':') {
            return Some(match kind.to_ascii_lowercase().as_str() {
                "env" => std::env::var(arg).unwrap_or_default(),
                "reg" => reg(arg),
                "wmi" => match arg.rsplit_once('.') {
                    Some((cls, prop)) if is_ident(cls) && is_ident(prop) => {
                        self.wmi_query("", &format!("SELECT {prop} FROM {cls}"), Some(prop))
                    }
                    _ => String::new(),
                },
                "wmiq" => {
                    let (ns, q) = match arg.split_once('|') {
                        Some((ns, q)) if !ns.to_ascii_uppercase().starts_with("SELECT") => (ns.trim(), q.trim()),
                        _ => ("", arg.trim()),
                    };
                    self.wmi_query(ns, q, None)
                }
                "file" => file_contents(&win::expand_env(arg)),
                "fileversion" => file_version(&win::expand_env(arg)),
                "filetime" => file_time(&win::expand_env(arg)),
                "script" => run_script(&win::expand_env(arg)),
                _ => return None,
            });
        }
        const CV: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\";
        Some(match token.to_ascii_lowercase().as_str() {
            "computername" => env("COMPUTERNAME"),
            "username" => env("USERNAME"),
            "domain" => env("USERDOMAIN"),
            "machinedomain" => machine_domain(),
            "dnsdomain" => computer_name_ex(ComputerNameDnsDomain),
            "logonserver" => env("LOGONSERVER").trim_start_matches('\\').to_string(),
            "os" => {
                let name = reg(&format!("{CV}ProductName"));
                let build: u32 = reg(&format!("{CV}CurrentBuildNumber")).parse().unwrap_or(0);
                // ProductName still says "Windows 10" on Windows 11.
                if build >= 22000 {
                    name.replace("Windows 10", "Windows 11")
                } else {
                    name
                }
            }
            "osversion" => {
                let mut disp = reg(&format!("{CV}DisplayVersion"));
                if disp.is_empty() {
                    disp = reg(&format!("{CV}ReleaseId"));
                }
                let b = os_build();
                if disp.is_empty() {
                    format!("(build {b})")
                } else {
                    format!("{disp} (build {b})")
                }
            }
            "osbuild" => os_build(),
            "servicepack" => reg(&format!("{CV}CSDVersion")),
            "systemtype" => match reg(r"HKLM\SYSTEM\CurrentControlSet\Control\ProductOptions\ProductType").as_str() {
                "WinNT" => "Workstation".into(),
                "ServerNT" => "Server".into(),
                "LanmanNT" => "Domain Controller".into(),
                o => o.to_string(),
            },
            "architecture" => architecture(),
            "boottime" => {
                let boot = win::now_filetime_u64().saturating_sub(unsafe { GetTickCount64() } * 10_000);
                win::filetime_to_local(win::u64_to_filetime(boot))
                    .map(|st| win::format_local(&st))
                    .unwrap_or_default()
            }
            "uptime" => {
                let mins = unsafe { GetTickCount64() } / 60_000;
                let (d, hr, m) = (mins / 1440, (mins / 60) % 24, mins % 60);
                if d > 0 {
                    format!("{d}d {hr}h {m}m")
                } else if hr > 0 {
                    format!("{hr}h {m}m")
                } else {
                    format!("{m}m")
                }
            }
            "cpu" => {
                let n = reg(r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0\ProcessorNameString");
                format!(
                    "{} ({} logical)",
                    n.split_whitespace().collect::<Vec<_>>().join(" "),
                    logical_cpus()
                )
            }
            "cores" => format!("{} logical", logical_cpus()),
            "memory" => format!("{} GB", gb(mem().ullTotalPhys, 0)),
            "freememory" => {
                let m = mem();
                format!("{} GB free of {} GB", gb(m.ullAvailPhys, 1), gb(m.ullTotalPhys, 0))
            }
            "disks" => volumes(true),
            "volumes" => volumes(false),
            "ipv4" => self.nic_lines(|n| n.v4.iter().map(|a| format!("{a} ({})", n.name)).collect()),
            "ipv6" => self.nic_lines(|n| n.v6.iter().map(|a| format!("{a} ({})", n.name)).collect()),
            "subnet" => self.nic_lines(|n| n.masks.clone()),
            "gateway" => self.nic_lines(|n| n.gateways.clone()),
            "dns" => self.nic_lines(|n| n.dns.clone()),
            "dhcpserver" => self.nic_lines(|n| n.dhcp.clone()),
            "mac" => self.nic_lines(|n| {
                if n.mac.is_empty() {
                    vec![]
                } else {
                    vec![format!("{} ({})", n.mac, n.name)]
                }
            }),
            "networkcard" => self.nic_lines(|n| vec![n.description.clone()]),
            "networkspeed" => self.nic_lines(|n| vec![format!("{} ({})", speed(n.speed), n.name)]),
            "networktype" => self.nic_lines(|n| vec![format!("{} ({})", n.kind, n.name)]),
            "manufacturer" => reg(r"HKLM\HARDWARE\DESCRIPTION\System\BIOS\SystemManufacturer"),
            "model" => reg(r"HKLM\HARDWARE\DESCRIPTION\System\BIOS\SystemProductName"),
            "bios" => [
                reg(r"HKLM\HARDWARE\DESCRIPTION\System\BIOS\BIOSVersion"),
                reg(r"HKLM\HARDWARE\DESCRIPTION\System\BIOS\BIOSReleaseDate"),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
            "serial" => self.wmi_query("", "SELECT SerialNumber FROM Win32_BIOS", Some("SerialNumber")),
            "ieversion" => {
                let v = reg(r"HKLM\SOFTWARE\Microsoft\Internet Explorer\svcVersion");
                if v.is_empty() {
                    reg(r"HKLM\SOFTWARE\Microsoft\Internet Explorer\Version")
                } else {
                    v
                }
            }
            "timezone" => reg(r"HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation\TimeZoneKeyName"),
            "timestamp" => win::format_local(&win::now_local()),
            _ => return None,
        })
    }

    // ------------------------------------------------------------------ network

    fn nic_lines(&mut self, f: impl Fn(&Nic) -> Vec<String>) -> String {
        if self.nics.is_none() {
            self.nics = Some(adapters(self.hide_virtual));
        }
        let mut seen = Vec::<String>::new();
        for n in self.nics.as_ref().unwrap() {
            for s in f(n) {
                if !s.trim().is_empty() && !seen.contains(&s) {
                    seen.push(s);
                }
            }
        }
        seen.join("\n")
    }

    // ------------------------------------------------------------------ WMI

    fn services(&mut self, namespace: &str) -> Option<IWbemServices> {
        let ns = if namespace.is_empty() { r"ROOT\CIMV2" } else { namespace };
        if !namespace.is_empty() {
            return connect_wmi(ns);
        }
        if self.wmi.is_none() {
            self.wmi = Some(connect_wmi(ns));
        }
        self.wmi.clone().flatten()
    }

    /// Runs a WQL query. With `prop`, returns that property of each row; otherwise every non-system
    /// property of each row ("Name=Value" when a row has several).
    fn wmi_query(&mut self, namespace: &str, query: &str, prop: Option<&str>) -> String {
        let Some(svc) = self.services(namespace) else {
            return String::new();
        };
        let mut out = Vec::new();
        unsafe {
            let Ok(en) = svc.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            ) else {
                win::log(&format!("WMI query failed: {query}"));
                return String::new();
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let mut row = [None];
                let mut got = 0u32;
                let hr = en.Next(5000, &mut row, &mut got);
                if hr.is_err() || got == 0 || Instant::now() > deadline {
                    break;
                }
                let Some(obj) = row[0].take() else { break };
                if let Some(p) = prop {
                    let mut v = VARIANT::default();
                    if obj.Get(&to_hstring(p), 0, &mut v, None, None).is_ok() {
                        push_variant(&v, &mut out);
                    }
                    let _ = VariantClear(&mut v);
                } else {
                    let mut cells = Vec::new();
                    if obj.BeginEnumeration(WBEM_FLAG_NONSYSTEM_ONLY.0).is_ok() {
                        loop {
                            let mut name = BSTR::new();
                            let mut v = VARIANT::default();
                            let (mut ty, mut fl) = (0i32, 0i32);
                            if obj.Next(0, &mut name, &mut v, &mut ty, &mut fl).is_err() || name.is_empty() {
                                break;
                            }
                            let mut vals = Vec::new();
                            push_variant(&v, &mut vals);
                            let _ = VariantClear(&mut v);
                            if !vals.is_empty() {
                                cells.push((name.to_string(), vals.join(", ")));
                            }
                        }
                        let _ = obj.EndEnumeration();
                    }
                    if cells.len() == 1 {
                        out.push(cells.remove(0).1);
                    } else if !cells.is_empty() {
                        out.push(cells.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("  "));
                    }
                }
            }
        }
        out.retain(|s| !s.trim().is_empty());
        out.join("\n")
    }
}

impl Source for SysInfo {
    fn get(&mut self, token: &str) -> Option<String> {
        let key = token.to_string();
        if let Some(v) = self.cache.get(&key) {
            return Some(v.clone());
        }
        let v = self.compute(token)?;
        self.cache.insert(key, v.clone());
        Some(v)
    }
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

fn os_build() -> String {
    const CV: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\";
    let b = reg(&format!("{CV}CurrentBuildNumber"));
    let ubr = reg(&format!("{CV}UBR"));
    if ubr.is_empty() { b } else { format!("{b}.{ubr}") }
}

fn architecture() -> String {
    let a = env("PROCESSOR_ARCHITEW6432");
    let a = if a.is_empty() { env("PROCESSOR_ARCHITECTURE") } else { a };
    match a.to_ascii_uppercase().as_str() {
        "AMD64" => "64-bit (x64)".into(),
        "ARM64" => "64-bit (ARM64)".into(),
        "X86" => "32-bit (x86)".into(),
        o => o.to_string(),
    }
}

fn logical_cpus() -> u32 {
    std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1)
}

fn mem() -> MEMORYSTATUSEX {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    m
}

fn gb(bytes: u64, decimals: usize) -> String {
    format!("{:.*}", decimals, bytes as f64 / 1024f64.powi(3))
}

fn speed(bps: u64) -> String {
    if bps == 0 || bps == u64::MAX {
        "unknown".into()
    } else if bps >= 1_000_000_000 {
        format!("{} Gbps", (bps as f64 / 1e9 * 10.0).round() / 10.0)
    } else {
        format!("{} Mbps", bps / 1_000_000)
    }
}

fn computer_name_ex(kind: COMPUTER_NAME_FORMAT) -> String {
    unsafe {
        let mut n = 0u32;
        let _ = GetComputerNameExW(kind, None, &mut n);
        if n == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize + 1];
        if GetComputerNameExW(kind, Some(PWSTR(buf.as_mut_ptr())), &mut n).is_err() {
            return String::new();
        }
        string_from_utf16(&buf)
    }
}

fn machine_domain() -> String {
    unsafe {
        let mut name = PWSTR::null();
        let mut status = NETSETUP_JOIN_STATUS::default();
        if NetGetJoinInformation(PCWSTR::null(), &mut name, &mut status) != 0 {
            return String::new();
        }
        let s = name.to_string().unwrap_or_default();
        NetApiBufferFree(Some(name.0 as *const _));
        #[allow(non_upper_case_globals)]
        match status {
            NetSetupDomainName => s,
            NetSetupWorkgroupName => format!("{s} (workgroup)"),
            _ => String::new(),
        }
    }
}

fn volumes(fixed_only: bool) -> String {
    let mut lines = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let hr = to_hstring(&root);
        let ty = unsafe { GetDriveTypeW(&hr) };
        let kind = match ty {
            DRIVE_FIXED => "",
            DRIVE_REMOVABLE => "removable",
            DRIVE_REMOTE => "network",
            DRIVE_CDROM => "optical",
            DRIVE_RAMDISK => "RAM disk",
            _ => continue,
        };
        if fixed_only && ty != DRIVE_FIXED {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        let mut fs = [0u16; 32];
        unsafe {
            if GetDiskFreeSpaceExW(&hr, Some(&mut free), Some(&mut total), None).is_err() {
                if !fixed_only {
                    lines.push(format!("{} ({kind}, not ready)", &root[..2]));
                }
                continue;
            }
            let _ = GetVolumeInformationW(&hr, None, None, None, None, Some(&mut fs));
        }
        let fsname = string_from_utf16(&fs);
        let extra = [kind, fsname.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("{} {} GB free of {} GB ({extra})", &root[..2], gb(free, 0), gb(total, 0)));
    }
    lines.join("\n")
}

// ---------------------------------------------------------------------------- network

// Host-side virtual adapters. Plain "Hyper-V" is deliberately absent: a VM's own NIC is the
// "Microsoft Hyper-V Network Adapter", and that one is real from the guest's point of view.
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

fn sockaddr(sa: &SOCKET_ADDRESS) -> Option<IpAddr> {
    if sa.lpSockaddr.is_null() {
        return None;
    }
    unsafe {
        let p = sa.lpSockaddr as *const u8;
        let family = u16::from_ne_bytes([*p, *p.add(1)]);
        match family {
            2 if sa.iSockaddrLength >= 8 => Some(IpAddr::V4(Ipv4Addr::new(*p.add(4), *p.add(5), *p.add(6), *p.add(7)))),
            23 if sa.iSockaddrLength >= 24 => {
                let mut b = [0u8; 16];
                std::ptr::copy_nonoverlapping(p.add(8), b.as_mut_ptr(), 16);
                Some(IpAddr::V6(Ipv6Addr::from(b)))
            }
            _ => None,
        }
    }
}

fn mask(prefix: u8) -> String {
    let m: u32 = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32) as u32) };
    Ipv4Addr::from(m).to_string()
}

fn adapters(hide_virtual: bool) -> Vec<Nic> {
    let mut out = Vec::new();
    let mut hidden = Vec::new();
    unsafe {
        let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
        let mut size = 32 * 1024u32;
        let mut buf: Vec<u64>;
        loop {
            buf = vec![0u64; size as usize / 8 + 1];
            let r = GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
            if r == 111 {
                continue; // ERROR_BUFFER_OVERFLOW: size was updated
            }
            if r != 0 {
                return out;
            }
            break;
        }
        let mut a = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !a.is_null() {
            let ad = &*a;
            a = ad.Next;
            if ad.OperStatus != IfOperStatusUp || ad.IfType == IF_TYPE_SOFTWARE_LOOPBACK || ad.IfType == IF_TYPE_TUNNEL {
                continue;
            }
            let name = ad.FriendlyName.to_string().unwrap_or_default();
            let description = ad.Description.to_string().unwrap_or_default();
            let (n, d) = (name.to_lowercase(), description.to_lowercase());
            let is_virtual = hide_virtual && VIRTUAL_HINTS.iter().any(|h| n.contains(h) || d.contains(h));
            let mut nic = Nic {
                mac: ad.PhysicalAddress[..(ad.PhysicalAddressLength as usize).min(8)]
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join("-"),
                kind: match ad.IfType {
                    IF_TYPE_ETHERNET_CSMACD => "Ethernet",
                    IF_TYPE_IEEE80211 => "Wi-Fi",
                    IF_TYPE_WWANPP | 244 => "Mobile broadband",
                    IF_TYPE_PPP => "PPP / VPN",
                    _ => "Other",
                },
                speed: ad.TransmitLinkSpeed.max(ad.ReceiveLinkSpeed),
                name,
                description,
                ..Default::default()
            };
            let mut u = ad.FirstUnicastAddress;
            while !u.is_null() {
                let ua = &*u;
                match sockaddr(&ua.Address) {
                    Some(IpAddr::V4(ip)) if !ip.is_link_local() => {
                        nic.v4.push(ip.to_string());
                        nic.masks.push(mask(ua.OnLinkPrefixLength));
                    }
                    Some(IpAddr::V6(ip)) if (ip.segments()[0] & 0xffc0) != 0xfe80 => nic.v6.push(ip.to_string()),
                    _ => {}
                }
                u = ua.Next;
            }
            if nic.v4.is_empty() && nic.v6.is_empty() {
                continue;
            }
            let mut g = ad.FirstGatewayAddress;
            while !g.is_null() {
                if let Some(ip) = sockaddr(&(*g).Address) {
                    if !ip.is_unspecified() && !matches!(ip, IpAddr::V6(v) if (v.segments()[0] & 0xffc0) == 0xfe80) {
                        nic.gateways.push(ip.to_string());
                    }
                }
                g = (*g).Next;
            }
            let mut d = ad.FirstDnsServerAddress;
            while !d.is_null() {
                if let Some(IpAddr::V4(ip)) = sockaddr(&(*d).Address) {
                    nic.dns.push(ip.to_string());
                }
                d = (*d).Next;
            }
            if let Some(ip) = sockaddr(&ad.Dhcpv4Server) {
                if !ip.is_unspecified() {
                    nic.dhcp.push(ip.to_string());
                }
            }
            if is_virtual { hidden.push(nic) } else { out.push(nic) }
        }
    }
    // If everything looked virtual (a VM guest, say), showing something beats showing nothing.
    if out.is_empty() {
        out = hidden;
    }
    // The adapter with a default gateway carries the traffic, so list it first.
    out.sort_by_key(|n| (n.gateways.is_empty(), n.name.to_lowercase()));
    out
}

// ---------------------------------------------------------------------------- WMI

fn connect_wmi(namespace: &str) -> Option<IWbemServices> {
    unsafe {
        let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let svc = loc
            .ConnectServer(
                &BSTR::from(namespace),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )
            .map_err(|e| win::log(&format!("WMI connect {namespace}: {e}")))
            .ok()?;
        let _ = CoSetProxyBlanket(
            &svc,
            10, // RPC_C_AUTHN_WINNT
            0,  // RPC_C_AUTHZ_NONE
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Some(svc)
    }
}

/// Appends a VARIANT's value(s) as text. Handles scalars and one-dimensional arrays.
unsafe fn push_variant(v: &VARIANT, out: &mut Vec<String>) {
    unsafe {
        let vt = v.Anonymous.Anonymous.vt;
        if vt == VT_EMPTY || vt == VT_NULL {
            return;
        }
        if vt.0 & VT_ARRAY.0 != 0 {
            let psa = v.Anonymous.Anonymous.Anonymous.parray;
            let elem = VARENUM(vt.0 & !VT_ARRAY.0);
            let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(psa, 1), SafeArrayGetUBound(psa, 1)) else {
                return;
            };
            for i in lo..=hi {
                let mut item = VARIANT::default();
                let inner = &mut item.Anonymous.Anonymous;
                let ok = if elem == VT_BSTR {
                    let mut b = BSTR::new();
                    let r = SafeArrayGetElement(psa, &i, &mut b as *mut _ as *mut _).is_ok();
                    if r {
                        out.push(b.to_string());
                    }
                    false
                } else if elem == VT_VARIANT {
                    SafeArrayGetElement(psa, &i, &mut item as *mut _ as *mut _).is_ok()
                } else {
                    inner.vt = elem;
                    SafeArrayGetElement(psa, &i, &mut inner.Anonymous as *mut _ as *mut _).is_ok()
                };
                if ok {
                    push_variant(&item, out);
                }
                let _ = VariantClear(&mut item);
            }
            return;
        }
        let mut s = VARIANT::default();
        if VariantChangeType(&mut s, v, VAR_CHANGE_FLAGS(0), VT_BSTR).is_ok() {
            let text = (*s.Anonymous.Anonymous.Anonymous.bstrVal).to_string();
            out.push(text.trim().to_string());
        }
        let _ = VariantClear(&mut s);
    }
}

// ---------------------------------------------------------------------------- files & scripts

fn file_contents(path: &str) -> String {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() <= 64 * 1024 => {
            // UTF-16 LE with BOM (e.g. PowerShell 5 "Out-File") or UTF-8.
            if bytes.starts_with(&[0xFF, 0xFE]) {
                let w: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&w)
            } else {
                String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes)).into_owned()
            }
            .trim()
            .to_string()
        }
        _ => String::new(),
    }
}

fn file_version(path: &str) -> String {
    unsafe {
        let hp = to_hstring(path);
        let size = GetFileVersionInfoSizeW(&hp, None);
        if size == 0 {
            return String::new();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(&hp, None, size, data.as_mut_ptr() as *mut _).is_err() {
            return String::new();
        }
        let mut p = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(data.as_ptr() as *const _, &to_hstring("\\"), &mut p, &mut len).as_bool() || p.is_null() {
            return String::new();
        }
        let fi = &*(p as *const VS_FIXEDFILEINFO);
        format!(
            "{}.{}.{}.{}",
            fi.dwFileVersionMS >> 16,
            fi.dwFileVersionMS & 0xFFFF,
            fi.dwFileVersionLS >> 16,
            fi.dwFileVersionLS & 0xFFFF
        )
    }
}

fn file_time(path: &str) -> String {
    let Ok(m) = std::fs::metadata(path) else {
        return String::new();
    };
    let Ok(t) = m.modified() else {
        return String::new();
    };
    let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) else {
        return String::new();
    };
    // FILETIME counts 100 ns ticks since 1601-01-01.
    let ft = d.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    win::filetime_to_local(win::u64_to_filetime(ft))
        .map(|st| win::format_local(&st))
        .unwrap_or_default()
}

fn run_script(path: &str) -> String {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut cmd = match ext.as_str() {
        "ps1" => {
            let mut c = Command::new("powershell.exe");
            c.args(["-NoProfile", "-NonInteractive", "-File", path]);
            c
        }
        "vbs" | "js" => {
            let mut c = Command::new("cscript.exe");
            c.args(["//NoLogo", "//B", path]);
            // //B suppresses error dialogs and prompts; WScript.Echo still goes to stdout.
            c
        }
        "cmd" | "bat" => {
            let mut c = Command::new("cmd.exe");
            c.args(["/d", "/c", path]);
            c
        }
        _ => return String::new(),
    };
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let Ok(mut child) = child else {
        return String::new();
    };
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut v = Vec::new();
        let _ = stdout.by_ref().take(64 * 1024).read_to_end(&mut v);
        v
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                win::log(&format!("Script timed out: {path}"));
                break;
            }
        }
    }
    let bytes = reader.join().unwrap_or_default();
    String::from_utf8_lossy(&bytes).replace("\r\n", "\n").trim().to_string()
}
