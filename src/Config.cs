using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.Serialization;
using System.Runtime.Serialization.Json;
using System.Text;

namespace DeskInfo
{
    [DataContract]
    internal sealed class InfoLine
    {
        [DataMember(Name = "label")] public string Label;
        [DataMember(Name = "value")] public string Value;
    }

    [DataContract]
    internal sealed class Config
    {
        // Layout ---------------------------------------------------------------
        /// <summary>TopLeft, TopRight, BottomLeft, BottomRight, Center</summary>
        [DataMember(Name = "position", Order = 1)] public string Position;
        /// <summary>Distance from the edge of the work area (taskbar excluded), in DIPs (scaled per monitor DPI).</summary>
        [DataMember(Name = "margin", Order = 2)] public int Margin;
        /// <summary>"All" = info on every monitor, "Primary" = info only on the primary monitor.
        /// Other monitors still get a correctly-sized copy of the wallpaper.</summary>
        [DataMember(Name = "monitors", Order = 3)] public string Monitors;

        // Typography -----------------------------------------------------------
        [DataMember(Name = "font", Order = 4)] public string Font;
        /// <summary>Point size at 100% scaling. Automatically scaled for each monitor's DPI.</summary>
        [DataMember(Name = "fontSize", Order = 5)] public float FontSize;
        [DataMember(Name = "titleFontSize", Order = 6)] public float TitleFontSize;
        [DataMember(Name = "titleColor", Order = 7)] public string TitleColor;
        [DataMember(Name = "labelColor", Order = 8)] public string LabelColor;
        [DataMember(Name = "valueColor", Order = 9)] public string ValueColor;
        [DataMember(Name = "textShadow", Order = 10)] public bool TextShadow;

        // Panel behind the text --------------------------------------------------
        /// <summary>#AARRGGBB. Use #00000000 for no panel.</summary>
        [DataMember(Name = "panelColor", Order = 11)] public string PanelColor;
        [DataMember(Name = "panelPadding", Order = 12)] public int PanelPadding;
        [DataMember(Name = "panelCornerRadius", Order = 13)] public int PanelCornerRadius;

        // Content ----------------------------------------------------------------
        [DataMember(Name = "title", Order = 14)] public string Title;
        [DataMember(Name = "lines", Order = 15)] public InfoLine[] Lines;
        /// <summary>Skip lines whose value expands to nothing (e.g. no domain).</summary>
        [DataMember(Name = "hideEmptyLines", Order = 16)] public bool HideEmptyLines;
        /// <summary>Hide Hyper-V / WSL / VMware / VirtualBox / Bluetooth adapters from network fields.</summary>
        [DataMember(Name = "hideVirtualAdapters", Order = 17)] public bool HideVirtualAdapters;

        // Background -------------------------------------------------------------
        /// <summary>Optional: always use this image instead of the user's current wallpaper.</summary>
        [DataMember(Name = "wallpaperOverride", Order = 18)] public string WallpaperOverride;
        /// <summary>Used when the wallpaper is a solid colour / can't be read.</summary>
        [DataMember(Name = "fallbackBackgroundColor", Order = 19)] public string FallbackBackgroundColor;

        // Watch mode -------------------------------------------------------------
        /// <summary>In --watch mode, also redraw every N minutes (0 = only on events).</summary>
        [DataMember(Name = "refreshMinutes", Order = 20)] public int RefreshMinutes;

        public Config() => SetDefaults();

        [OnDeserializing]
        private void OnDeserializing(StreamingContext _) => SetDefaults();

        private void SetDefaults()
        {
            Position = "TopRight";
            Margin = 24;
            Monitors = "All";
            Font = "Segoe UI";
            FontSize = 10f;
            TitleFontSize = 20f;
            TitleColor = "#FFFFFFFF";
            LabelColor = "#B4FFFFFF";
            ValueColor = "#FFFFFFFF";
            TextShadow = true;
            PanelColor = "#73000000";
            PanelPadding = 16;
            PanelCornerRadius = 10;
            Title = "{ComputerName}";
            Lines = DefaultLines();
            HideEmptyLines = true;
            HideVirtualAdapters = true;
            WallpaperOverride = "";
            FallbackBackgroundColor = "#FF1F2A44";
            RefreshMinutes = 0;
        }

        private static InfoLine[] DefaultLines() => new[]
        {
            L("User", "{Domain}\\{UserName}"),
            L("OS", "{OS} {OSVersion}"),
            L("Boot time", "{BootTime}"),
            L("Uptime", "{Uptime}"),
            L("IP address", "{IPv4}"),
            L("Gateway", "{Gateway}"),
            L("DNS", "{DNS}"),
            L("MAC", "{MAC}"),
            L("CPU", "{CPU}"),
            L("Memory", "{Memory}"),
            L("Disks", "{Disks}"),
            L("Model", "{Manufacturer} {Model}"),
            L("Serial", "{Serial}"),
            L("Logon server", "{LogonServer}"),
            L("Updated", "{Timestamp}"),
        };

        private static InfoLine L(string label, string value) => new InfoLine { Label = label, Value = value };

        // ------------------------------------------------------------------------

        public static string DefaultPath()
        {
            // Portable mode: a config.json next to the exe wins.
            string exeDir = Path.GetDirectoryName(typeof(Config).Assembly.Location) ?? ".";
            string portable = Path.Combine(exeDir, "config.json");
            if (File.Exists(portable)) return portable;
            return Path.Combine(Paths.AppData, "config.json");
        }

        public static Config Load(string path, bool createIfMissing)
        {
            if (!File.Exists(path))
            {
                var def = new Config();
                if (createIfMissing)
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(path));
                    File.WriteAllText(path, def.ToJson(), new UTF8Encoding(false));
                }
                return def;
            }

            var ser = new DataContractJsonSerializer(typeof(Config));
            using (var fs = File.OpenRead(path))
            {
                var cfg = (Config)ser.ReadObject(fs);
                if (cfg.Lines == null) cfg.Lines = DefaultLines();
                return cfg;
            }
        }

        public string ToJson()
        {
            var ser = new DataContractJsonSerializer(typeof(Config));
            using (var ms = new MemoryStream())
            {
                using (var w = JsonReaderWriterFactory.CreateJsonWriter(ms, Encoding.UTF8, false, true, "  "))
                {
                    ser.WriteObject(w, this);
                }
                // DataContractJsonSerializer escapes "/" as "\/" which is legal but ugly.
                return Encoding.UTF8.GetString(ms.ToArray()).Replace("\\/", "/");
            }
        }

        public static Color ParseColor(string s, Color fallback)
        {
            if (string.IsNullOrWhiteSpace(s)) return fallback;
            s = s.Trim().TrimStart('#');
            try
            {
                if (s.Length == 6)
                    return Color.FromArgb(255, Convert.ToByte(s.Substring(0, 2), 16), Convert.ToByte(s.Substring(2, 2), 16), Convert.ToByte(s.Substring(4, 2), 16));
                if (s.Length == 8)
                    return Color.FromArgb(Convert.ToByte(s.Substring(0, 2), 16), Convert.ToByte(s.Substring(2, 2), 16), Convert.ToByte(s.Substring(4, 2), 16), Convert.ToByte(s.Substring(6, 2), 16));
                return Color.FromName(s);
            }
            catch { return fallback; }
        }
    }

    internal static class Paths
    {
        public static string AppData => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "DeskInfo");
        public static string LocalData => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DeskInfo");
        public static string Output => Path.Combine(LocalData, "rendered");
        public static string Sources => Path.Combine(LocalData, "originals");
        public static string State => Path.Combine(LocalData, "state.json");
        public static string Log => Path.Combine(LocalData, "deskinfo.log");
        public static string ThemesCache => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Microsoft", "Windows", "Themes");

        public static bool IsUnder(string path, string dir)
        {
            if (string.IsNullOrEmpty(path)) return false;
            try
            {
                string full = Path.GetFullPath(path).TrimEnd('\\');
                string d = Path.GetFullPath(dir).TrimEnd('\\') + "\\";
                return full.StartsWith(d, StringComparison.OrdinalIgnoreCase);
            }
            catch { return false; }
        }
    }

    internal static class Log
    {
        private static readonly object Gate = new object();

        public static void Write(string msg)
        {
            lock (Gate)
            {
                try
                {
                    Directory.CreateDirectory(Paths.LocalData);
                    var fi = new FileInfo(Paths.Log);
                    if (fi.Exists && fi.Length > 512 * 1024)
                    {
                        File.Delete(Paths.Log + ".old");
                        File.Move(Paths.Log, Paths.Log + ".old");
                    }
                    File.AppendAllText(Paths.Log, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture) + "  " + msg + Environment.NewLine);
                }
                catch { }
            }
        }
    }
}
