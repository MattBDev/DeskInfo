//! # Collecting system information
//!
//! Every `{Token}` in a line of the config (like `{CPU}` or `{IPv4}`) gets its value from here.
//! [`SysInfo`] answers "what is the value of this token?" by asking the right helper module:
//!
//! | File          | Answers                                                         |
//! |---------------|-----------------------------------------------------------------|
//! | `system.rs`   | computer, user, Windows version, CPU, memory, disks, BIOS       |
//! | `network.rs`  | IP addresses, gateways, DNS, MAC, adapter names and speeds      |
//! | `wmi.rs`      | `{wmi:...}` and `{wmiq:...}` (Windows' hardware database)       |
//! | `files.rs`    | `{file:...}`, `{fileversion:...}`, `{filetime:...}`, `{script:...}` |
//!
//! Values are worked out only when a line asks for them ("lazily"), and each is remembered for
//! the rest of the run, so `{IPv4}` used twice only asks Windows once.
//!
//! `SysInfo` implements the `Source` trait from `template.rs`. A trait is Rust's version of a
//! Java interface: `template.rs` only knows "something I can ask for token values", which is why
//! its tests can use a fake source and run on any computer.

mod files;
mod network;
mod system;
mod wmi;

use crate::template::Source;
use crate::win::{self, reg};
use std::collections::HashMap;

/// The built-in tokens, with a description of each. Shown by `--tokens` and in the settings window.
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
    (
        "Volumes",
        "All volumes incl. removable, network and optical",
    ),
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

/// The "custom" tokens, which take an argument after a colon.
pub const CUSTOM: &[(&str, &str)] = &[
    ("{env:NAME}", "Environment variable"),
    (
        "{reg:HKLM\\Path\\To\\Key\\ValueName}",
        "Registry value (HKLM, HKCU, HKU, HKCR)",
    ),
    (
        "{wmi:Win32_Class.Property}",
        "WMI property of every instance",
    ),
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
    (
        "{picture:logo.png|width=120|transparent}",
        "A picture (PNG, JPEG, WebP...); width and transparent are optional",
    ),
];

/// Looks up token values for one drawing pass and remembers the answers.
pub struct SysInfo {
    /// Leave out virtual network adapters (Hyper-V, VPNs, Docker...).
    hide_virtual: bool,
    /// Answers we've already worked out, by token text. Like a Java `HashMap<String, String>`.
    cache: HashMap<String, String>,
    /// The network adapters, read the first time a network token is used. `None` = not read yet.
    adapters: Option<Vec<network::Adapter>>,
    /// The connection to WMI, opened the first time it's needed.
    wmi: wmi::Wmi,
}

impl SysInfo {
    pub fn new(hide_virtual_adapters: bool) -> Self {
        Self {
            hide_virtual: hide_virtual_adapters,
            cache: HashMap::new(),
            adapters: None,
            wmi: wmi::Wmi::new(),
        }
    }

    /// Works out one token's value. `None` means "not a token we know", and the template then
    /// leaves the `{Token}` text visible so the user can spot the typo.
    fn compute(&mut self, token: &str) -> Option<String> {
        // `{kind:argument}`, like `{env:PATH}`.
        if let Some((kind, argument)) = token.split_once(':') {
            return self.custom_token(kind, argument);
        }
        // Built-in tokens ignore letter case: `{cpu}` and `{CPU}` are the same.
        let name = token.to_ascii_lowercase();
        if let Some(value) = system::value(&name) {
            return Some(value);
        }
        if let Some(value) = network::value(&name, &mut self.adapters, self.hide_virtual) {
            return Some(value);
        }
        match name.as_str() {
            "serial" => Some(self.wmi.property("Win32_BIOS.SerialNumber")),
            _ => None,
        }
    }

    fn custom_token(&mut self, kind: &str, argument: &str) -> Option<String> {
        let value = match kind.to_ascii_lowercase().as_str() {
            "env" => std::env::var(argument).unwrap_or_default(),
            "reg" => reg(argument),
            "wmi" => self.wmi.property(argument),
            "wmiq" => self.wmi.custom_query(argument),
            // `expand_env` turns `%APPDATA%\x.txt` into a real path first.
            "file" => files::contents(&win::expand_env(argument)),
            "fileversion" => files::version(&win::expand_env(argument)),
            "filetime" => files::modified_time(&win::expand_env(argument)),
            "script" => files::run_script(&win::expand_env(argument)),
            _ => return None,
        };
        Some(value)
    }
}

impl Source for SysInfo {
    /// Returns the cached value if we have one; otherwise works it out and remembers it.
    fn get(&mut self, token: &str) -> Option<String> {
        if let Some(value) = self.cache.get(token) {
            return Some(value.clone());
        }
        let value = self.compute(token)?;
        self.cache.insert(token.to_string(), value.clone());
        Some(value)
    }
}
