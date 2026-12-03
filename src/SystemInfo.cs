using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Management;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Text;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace DeskInfo
{
    /// <summary>
    /// Expands {Tokens} in templates. Values are computed lazily and cached for one render pass.
    ///
    /// Built-in tokens: see <see cref="TokenNames"/>. Also:
    ///   {env:NAME}                         environment variable
    ///   {reg:HKLM\Path\To\Key\ValueName}   registry value (HKLM / HKCU)
    ///   {wmi:Win32_Class.Property}         WMI value (first instance)
    /// </summary>
    internal sealed class SystemInfo
    {
        private readonly Config _cfg;
        private readonly Dictionary<string, Func<string>> _providers;
        private readonly Dictionary<string, string> _cache = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        private List<NicInfo> _nics;

        public SystemInfo(Config cfg)
        {
            _cfg = cfg;
            _providers = new Dictionary<string, Func<string>>(StringComparer.OrdinalIgnoreCase)
            {
                ["ComputerName"] = () => Environment.MachineName,
                ["UserName"] = () => Environment.UserName,
                ["Domain"] = () => Environment.UserDomainName,
                ["DnsDomain"] = () => IPGlobalProperties.GetIPGlobalProperties().DomainName,
                ["LogonServer"] = () => (Environment.GetEnvironmentVariable("LOGONSERVER") ?? "").TrimStart('\\'),
                ["OS"] = OsName,
                ["OSVersion"] = OsVersion,
                ["OSBuild"] = OsBuild,
                ["Architecture"] = () => Environment.Is64BitOperatingSystem ? "64-bit" : "32-bit",
                ["BootTime"] = () => BootTime.ToString("g", CultureInfo.CurrentCulture),
                ["Uptime"] = Uptime,
                ["CPU"] = Cpu,
                ["Cores"] = () => Environment.ProcessorCount.ToString(CultureInfo.InvariantCulture) + " logical",
                ["Memory"] = Memory,
                ["FreeMemory"] = FreeMemory,
                ["Disks"] = Disks,
                ["IPv4"] = () => NicLines(n => n.IPv4.Select(a => $"{a} ({n.Name})")),
                ["IPv6"] = () => NicLines(n => n.IPv6.Select(a => $"{a} ({n.Name})")),
                ["Subnet"] = () => NicLines(n => n.Masks),
                ["Gateway"] = () => NicLines(n => n.Gateways),
                ["DNS"] = () => NicLines(n => n.Dns),
                ["MAC"] = () => NicLines(n => new[] { $"{n.Mac} ({n.Name})" }),
                ["Manufacturer"] = () => Reg(@"HKLM\HARDWARE\DESCRIPTION\System\BIOS\SystemManufacturer"),
                ["Model"] = () => Reg(@"HKLM\HARDWARE\DESCRIPTION\System\BIOS\SystemProductName"),
                ["BIOS"] = () => Join(" ", Reg(@"HKLM\HARDWARE\DESCRIPTION\System\BIOS\BIOSVersion"), Reg(@"HKLM\HARDWARE\DESCRIPTION\System\BIOS\BIOSReleaseDate")),
                ["Serial"] = () => Wmi("Win32_BIOS", "SerialNumber"),
                ["TimeZone"] = () => TimeZoneInfo.Local.DisplayName,
                ["Timestamp"] = () => DateTime.Now.ToString("g", CultureInfo.CurrentCulture),
            };
        }

        public static readonly string[] TokenNames =
        {
            "ComputerName", "UserName", "Domain", "DnsDomain", "LogonServer", "OS", "OSVersion", "OSBuild",
            "Architecture", "BootTime", "Uptime", "CPU", "Cores", "Memory", "FreeMemory", "Disks", "IPv4", "IPv6",
            "Subnet", "Gateway", "DNS", "MAC", "Manufacturer", "Model", "BIOS", "Serial", "TimeZone", "Timestamp",
        };

        private static readonly Regex TokenRx = new Regex(@"\{([A-Za-z0-9_]+(?::[^}]+)?)\}", RegexOptions.Compiled);

        /// <summary>Expands a template. Returns "" if every token in it was empty (so the line can be hidden).</summary>
        public string Expand(string template)
        {
            if (string.IsNullOrEmpty(template)) return "";
            bool anyToken = false, anyValue = false;
            string result = TokenRx.Replace(template, m =>
            {
                anyToken = true;
                string v = Get(m.Groups[1].Value);
                if (!string.IsNullOrWhiteSpace(v)) anyValue = true;
                return v ?? "";
            });
            if (anyToken && !anyValue) return "";
            // Tidy up leftovers from empty tokens, e.g. "\user" when there's no domain.
            result = Regex.Replace(result, @"^[\s\\]+|[ \t]+$", "", RegexOptions.Multiline);
            return result.Trim();
        }

        public string Get(string token)
        {
            if (_cache.TryGetValue(token, out var cached)) return cached;
            string value;
            try
            {
                int colon = token.IndexOf(':');
                if (colon > 0)
                {
                    string kind = token.Substring(0, colon), arg = token.Substring(colon + 1);
                    switch (kind.ToLowerInvariant())
                    {
                        case "env": value = Environment.GetEnvironmentVariable(arg) ?? ""; break;
                        case "reg": value = Reg(arg); break;
                        case "wmi":
                            int dot = arg.LastIndexOf('.');
                            value = dot > 0 ? Wmi(arg.Substring(0, dot), arg.Substring(dot + 1)) : "";
                            break;
                        default: value = "{" + token + "}"; break;
                    }
                }
                else if (_providers.TryGetValue(token, out var f)) value = f() ?? "";
                else value = "{" + token + "}"; // unknown: leave visible so the user notices the typo
            }
            catch (Exception ex)
            {
                Log.Write($"Token {token} failed: {ex.Message}");
                value = "";
            }
            _cache[token] = value;
            return value;
        }

        // ---------------------------------------------------------------- OS

        private const string CurrentVersionKey = @"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\";

        private static string OsName()
        {
            string name = Reg(CurrentVersionKey + "ProductName");
            // ProductName still says "Windows 10" on Windows 11 – fix it up from the build number.
            if (int.TryParse(Reg(CurrentVersionKey + "CurrentBuildNumber"), out int build) && build >= 22000)
                name = name.Replace("Windows 10", "Windows 11");
            return name;
        }

        private static string OsVersion()
        {
            string disp = Reg(CurrentVersionKey + "DisplayVersion");
            if (string.IsNullOrEmpty(disp)) disp = Reg(CurrentVersionKey + "ReleaseId");
            string build = OsBuild();
            return string.IsNullOrEmpty(disp) ? $"(build {build})" : $"{disp} (build {build})";
        }

        private static string OsBuild()
        {
            string b = Reg(CurrentVersionKey + "CurrentBuildNumber");
            string ubr = Reg(CurrentVersionKey + "UBR");
            return string.IsNullOrEmpty(ubr) ? b : b + "." + ubr;
        }

        // ---------------------------------------------------------------- Time

        private static DateTime BootTime => DateTime.Now - TimeSpan.FromMilliseconds(UptimeMs());

        // Environment.TickCount wraps after ~24.9 days; GetTickCount64 doesn't.
        private static double UptimeMs() => GetTickCount64();

        [System.Runtime.InteropServices.DllImport("kernel32.dll")]
        private static extern ulong GetTickCount64();

        private static string Uptime()
        {
            var t = TimeSpan.FromMilliseconds(UptimeMs());
            if (t.TotalDays >= 1) return $"{(int)t.TotalDays}d {t.Hours}h {t.Minutes}m";
            if (t.TotalHours >= 1) return $"{t.Hours}h {t.Minutes}m";
            return $"{t.Minutes}m";
        }

        // ---------------------------------------------------------------- Hardware

        private static string Cpu()
        {
            string name = Reg(@"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0\ProcessorNameString");
            name = Regex.Replace(name, @"\s+", " ").Trim();
            return $"{name} ({Environment.ProcessorCount} logical)";
        }

        private static Native.MEMORYSTATUSEX Mem()
        {
            var m = new Native.MEMORYSTATUSEX { dwLength = (uint)System.Runtime.InteropServices.Marshal.SizeOf(typeof(Native.MEMORYSTATUSEX)) };
            Native.GlobalMemoryStatusEx(ref m);
            return m;
        }

        private static string Memory() => Gb(Mem().ullTotalPhys, 0) + " GB";
        private static string FreeMemory() { var m = Mem(); return $"{Gb(m.ullAvailPhys, 1)} GB free of {Gb(m.ullTotalPhys, 0)} GB"; }

        private static string Gb(ulong bytes, int decimals) =>
            Math.Round(bytes / 1024d / 1024d / 1024d, decimals).ToString("0." + new string('0', Math.Max(decimals, 0)), CultureInfo.CurrentCulture).TrimEnd('.');

        private static string Disks()
        {
            var lines = new List<string>();
            foreach (var d in DriveInfo.GetDrives())
            {
                try
                {
                    if (d.DriveType != DriveType.Fixed || !d.IsReady) continue;
                    lines.Add($"{d.Name.TrimEnd('\\')} {Gb((ulong)d.AvailableFreeSpace, 0)} GB free of {Gb((ulong)d.TotalSize, 0)} GB ({d.DriveFormat})");
                }
                catch { }
            }
            return string.Join("\n", lines);
        }

        // ---------------------------------------------------------------- Network

        private sealed class NicInfo
        {
            public string Name;
            public string Mac;
            public bool HasGateway;
            public List<string> IPv4 = new List<string>(), IPv6 = new List<string>(), Masks = new List<string>(),
                                Gateways = new List<string>(), Dns = new List<string>();
        }

        private static readonly string[] VirtualHints =
            { "Hyper-V", "vEthernet", "VMware", "VirtualBox", "WSL", "Virtual", "Bluetooth", "Loopback", "TAP-", "Npcap", "ZeroTier", "Docker" };

        private List<NicInfo> Nics()
        {
            if (_nics != null) return _nics;
            var list = new List<NicInfo>();
            foreach (var ni in NetworkInterface.GetAllNetworkInterfaces())
            {
                if (ni.OperationalStatus != OperationalStatus.Up) continue;
                if (ni.NetworkInterfaceType == NetworkInterfaceType.Loopback || ni.NetworkInterfaceType == NetworkInterfaceType.Tunnel) continue;
                if (_cfg.HideVirtualAdapters && VirtualHints.Any(h =>
                        ni.Name.IndexOf(h, StringComparison.OrdinalIgnoreCase) >= 0 ||
                        ni.Description.IndexOf(h, StringComparison.OrdinalIgnoreCase) >= 0)) continue;

                var p = ni.GetIPProperties();
                var info = new NicInfo { Name = ni.Name, Mac = FormatMac(ni.GetPhysicalAddress()) };
                foreach (var ua in p.UnicastAddresses)
                {
                    if (ua.Address.AddressFamily == AddressFamily.InterNetwork)
                    {
                        if (ua.Address.ToString().StartsWith("169.254.")) continue; // APIPA = no real address
                        info.IPv4.Add(ua.Address.ToString());
                        if (ua.IPv4Mask != null) info.Masks.Add(ua.IPv4Mask.ToString());
                    }
                    else if (ua.Address.AddressFamily == AddressFamily.InterNetworkV6 && !ua.Address.IsIPv6LinkLocal)
                        info.IPv6.Add(ua.Address.ToString());
                }
                if (info.IPv4.Count == 0 && info.IPv6.Count == 0) continue;
                foreach (var g in p.GatewayAddresses)
                    if (g.Address != null && !g.Address.ToString().StartsWith("0.") && !g.Address.IsIPv6LinkLocal) info.Gateways.Add(g.Address.ToString());
                info.HasGateway = info.Gateways.Count > 0;
                foreach (var d in p.DnsAddresses)
                    if (d.AddressFamily == AddressFamily.InterNetwork) info.Dns.Add(d.ToString());
                list.Add(info);
            }
            // Adapters with a default gateway (the ones actually routing traffic) first.
            _nics = list.OrderByDescending(n => n.HasGateway).ThenBy(n => n.Name).ToList();
            return _nics;
        }

        private string NicLines(Func<NicInfo, IEnumerable<string>> select) =>
            string.Join("\n", Nics().SelectMany(select).Where(s => !string.IsNullOrWhiteSpace(s)).Distinct());

        private static string FormatMac(PhysicalAddress a)
        {
            var b = a?.GetAddressBytes();
            return b == null || b.Length == 0 ? "" : string.Join("-", b.Select(x => x.ToString("X2")));
        }

        // ---------------------------------------------------------------- Helpers

        public static string Reg(string fullPath)
        {
            int slash = fullPath.IndexOf('\\');
            int last = fullPath.LastIndexOf('\\');
            if (slash < 0 || last <= slash) return "";
            string hive = fullPath.Substring(0, slash).ToUpperInvariant();
            string sub = fullPath.Substring(slash + 1, last - slash - 1);
            string val = fullPath.Substring(last + 1);
            RegistryHive h;
            switch (hive)
            {
                case "HKLM": case "HKEY_LOCAL_MACHINE": h = RegistryHive.LocalMachine; break;
                case "HKCU": case "HKEY_CURRENT_USER": h = RegistryHive.CurrentUser; break;
                default: return "";
            }
            using (var root = RegistryKey.OpenBaseKey(h, RegistryView.Registry64))
            using (var k = root.OpenSubKey(sub))
            {
                object o = k?.GetValue(val);
                if (o is string[] arr) return string.Join("\n", arr);
                return o?.ToString()?.Trim() ?? "";
            }
        }

        private static string Wmi(string cls, string prop)
        {
            if (!Regex.IsMatch(cls, @"^\w+$") || !Regex.IsMatch(prop, @"^\w+$")) return "";
            using (var s = new ManagementObjectSearcher($"SELECT {prop} FROM {cls}"))
            {
                s.Options.Timeout = TimeSpan.FromSeconds(5);
                var sb = new StringBuilder();
                foreach (ManagementBaseObject o in s.Get())
                {
                    var v = o[prop]?.ToString()?.Trim();
                    if (!string.IsNullOrEmpty(v)) { if (sb.Length > 0) sb.Append('\n'); sb.Append(v); }
                }
                return sb.ToString();
            }
        }

        private static string Join(string sep, params string[] parts) => string.Join(sep, parts.Where(p => !string.IsNullOrWhiteSpace(p)));
    }
}
