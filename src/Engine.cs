using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.Serialization;
using System.Runtime.Serialization.Json;
using System.Security.Cryptography;
using System.Text;

namespace DeskInfo
{
    [DataContract]
    internal sealed class OriginalWallpaper
    {
        [DataMember] public string MonitorId;
        /// <summary>Where the user's wallpaper lives (may be null for a solid colour).</summary>
        [DataMember] public string Path;
        /// <summary>Our private copy, in case the original moves/rotates (Spotlight, theme cache, OneDrive...).</summary>
        [DataMember] public string Copy;
        [DataMember] public int Position;
        [DataMember] public uint BackgroundColor; // COLORREF 0x00BBGGRR
        [DataMember] public bool SolidColor;

        /// <summary>For restoring: the user's real file if it still exists.</summary>
        public string RestorePath =>
            !string.IsNullOrEmpty(Path) && File.Exists(Path) ? Path :
            !string.IsNullOrEmpty(Copy) && File.Exists(Copy) ? Copy : null;

        /// <summary>For rendering: our copy is preferred because it's known to be decodable.</summary>
        public string RenderPath =>
            !string.IsNullOrEmpty(Copy) && File.Exists(Copy) ? Copy :
            !string.IsNullOrEmpty(Path) && File.Exists(Path) ? Path : null;
    }

    [DataContract]
    internal sealed class State
    {
        [DataMember] public List<OriginalWallpaper> Monitors = new List<OriginalWallpaper>();
        /// <summary>Most recently captured wallpaper; used for monitors we've never seen (new dock, projector...).</summary>
        [DataMember] public OriginalWallpaper Default;
        [DataMember] public List<string> Rendered = new List<string>();

        public static State Load()
        {
            try
            {
                if (File.Exists(Paths.State))
                    using (var fs = File.OpenRead(Paths.State))
                    {
                        var s = (State)new DataContractJsonSerializer(typeof(State)).ReadObject(fs);
                        s.Monitors = s.Monitors ?? new List<OriginalWallpaper>();
                        s.Rendered = s.Rendered ?? new List<string>();
                        return s;
                    }
            }
            catch (Exception ex) { Log.Write("State unreadable, starting fresh: " + ex.Message); }
            return new State();
        }

        public void Save()
        {
            Directory.CreateDirectory(Paths.LocalData);
            string tmp = Paths.State + ".tmp";
            using (var fs = File.Create(tmp))
                new DataContractJsonSerializer(typeof(State)).WriteObject(fs, this);
            if (File.Exists(Paths.State)) File.Delete(Paths.State);
            File.Move(tmp, Paths.State);
        }

        public OriginalWallpaper For(string monitorId) =>
            Monitors.FirstOrDefault(m => string.Equals(m.MonitorId, monitorId, StringComparison.OrdinalIgnoreCase)) ?? Default;
    }

    internal sealed class MonitorDesc
    {
        public string Id;
        public int Index;
        public RECT Bounds;
        public RECT Work;
        public bool IsPrimary;
        public uint Dpi;
    }

    internal static class Engine
    {
        private static IDesktopWallpaper Create() => (IDesktopWallpaper)new DesktopWallpaperClass();

        public static List<MonitorDesc> Monitors(IDesktopWallpaper dw)
        {
            var list = new List<MonitorDesc>();
            uint n = dw.GetMonitorDevicePathCount();
            for (uint i = 0; i < n; i++)
            {
                try
                {
                    string id = dw.GetMonitorDevicePathAt(i);
                    RECT r = dw.GetMonitorRECT(id); // throws for monitors that are known but not attached
                    if (r.Width <= 0 || r.Height <= 0) continue;
                    var work = Native.WorkAreaForRect(r, out bool primary);
                    list.Add(new MonitorDesc { Id = id, Index = (int)i, Bounds = r, Work = work, IsPrimary = primary, Dpi = Native.DpiForRect(r) });
                }
                catch { /* detached monitor */ }
            }
            return list;
        }

        private static bool IsOurs(string path) => Paths.IsUnder(path, Paths.Output);

        /// <summary>True if any monitor currently shows a wallpaper that we didn't put there (i.e. the user changed it).</summary>
        public static bool HasForeignWallpaper()
        {
            var dw = Create();
            try
            {
                var state = State.Load();
                return Monitors(dw).Any(m => IsForeign(SafeGet(dw, m.Id), state.For(m.Id)));
            }
            finally { Marshal.ReleaseComObject(dw); }
        }

        private static bool IsForeign(string current, OriginalWallpaper known)
        {
            if (known == null) return true;                       // never seen: capture whatever is there
            if (string.IsNullOrEmpty(current)) return false;     // ambiguous (new monitor, solid colour): keep what we know
            if (IsOurs(current)) return false;
            // Windows sometimes reports its own transcoded cache of *our* image after a dock/undock.
            if (Paths.IsUnder(current, Paths.ThemesCache)) return false;
            return true;
        }

        private static string SafeGet(IDesktopWallpaper dw, string id)
        {
            try { return dw.GetWallpaper(id) ?? ""; } catch { return ""; }
        }

        /// <summary>Main operation: capture originals, render every monitor, set the wallpapers.</summary>
        /// <param name="previewDir">If set, only write the images there and don't touch the desktop.</param>
        public static void Apply(Config cfg, string previewDir = null, bool recapture = false)
        {
            var dw = Create();
            try
            {
                var state = State.Load();
                var monitors = Monitors(dw);
                if (monitors.Count == 0) { Log.Write("No active monitors found."); return; }

                // 1. Learn what the user's real wallpaper is (per monitor) without ever learning our own output.
                WallpaperPosition globalPos;
                try { globalPos = dw.GetPosition(); } catch { globalPos = WallpaperPosition.Fill; }
                uint bgColor;
                try { bgColor = dw.GetBackgroundColor(); } catch { bgColor = 0; }

                foreach (var m in monitors)
                {
                    string cur = SafeGet(dw, m.Id);
                    var known = state.Monitors.FirstOrDefault(x => string.Equals(x.MonitorId, m.Id, StringComparison.OrdinalIgnoreCase));
                    bool foreign = recapture ? !IsOurs(cur) : IsForeign(cur, known ?? state.Default);
                    if (!foreign)
                    {
                        if (known == null && state.Default != null) state.Monitors.Add(Clone(state.Default, m.Id));
                        continue;
                    }

                    var captured = Capture(m.Id, cur, globalPos, bgColor);
                    state.Monitors.RemoveAll(x => string.Equals(x.MonitorId, m.Id, StringComparison.OrdinalIgnoreCase));
                    state.Monitors.Add(captured);
                    state.Default = Clone(captured, null);
                    Log.Write($"Captured wallpaper for monitor {m.Index}: '{(captured.SolidColor ? "(solid colour)" : captured.Path)}' pos={(WallpaperPosition)captured.Position}");
                }

                // 2. Gather the info once.
                var si = new SystemInfo(cfg);
                var info = Renderer.BuildInfo(cfg, si);
                bool primaryOnly = string.Equals(cfg.Monitors, "Primary", StringComparison.OrdinalIgnoreCase);

                // Bounding box of the whole desktop (only needed for Span).
                var virt = new RECT
                {
                    Left = monitors.Min(m => m.Bounds.Left), Top = monitors.Min(m => m.Bounds.Top),
                    Right = monitors.Max(m => m.Bounds.Right), Bottom = monitors.Max(m => m.Bounds.Bottom),
                };

                // 3. Render each monitor at its native resolution.
                string outDir = previewDir ?? Paths.Output;
                Directory.CreateDirectory(outDir);
                var cache = new Dictionary<string, Image>(StringComparer.OrdinalIgnoreCase);
                var results = new List<(MonitorDesc mon, string file)>();
                try
                {
                    foreach (var m in monitors)
                    {
                        var orig = state.For(m.Id);
                        string src = !string.IsNullOrWhiteSpace(cfg.WallpaperOverride) && File.Exists(Environment.ExpandEnvironmentVariables(cfg.WallpaperOverride))
                            ? Environment.ExpandEnvironmentVariables(cfg.WallpaperOverride)
                            : orig?.RenderPath;
                        var pos = !string.IsNullOrWhiteSpace(cfg.WallpaperOverride) ? WallpaperPosition.Fill
                                : (WallpaperPosition)(orig?.Position ?? (int)WallpaperPosition.Fill);
                        Color bg = orig != null && orig.SolidColor
                            ? ColorFromRef(orig.BackgroundColor)
                            : Config.ParseColor(cfg.FallbackBackgroundColor, Color.FromArgb(31, 42, 68));

                        Image img = null;
                        if (src != null && !cache.TryGetValue(src, out img))
                        {
                            img = LoadImage(src);
                            cache[src] = img;
                        }

                        var b = m.Bounds;
                        var workLocal = new Rectangle(m.Work.Left - b.Left, m.Work.Top - b.Top, m.Work.Width, m.Work.Height);
                        bool drawInfo = !primaryOnly || m.IsPrimary;

                        using (var bmp = Renderer.Render(cfg, b.Width, b.Height, m.Dpi, workLocal, img,
                                   pos, bg, drawInfo ? info : null,
                                   spanBounds: new Rectangle(virt.Left - b.Left, virt.Top - b.Top, virt.Width, virt.Height)))
                        {
                            // Unique name every time: Windows caches wallpapers by path and may ignore
                            // a re-set of the same file name.
                            string file = Path.Combine(outDir, $"monitor{m.Index}_{b.Width}x{b.Height}_{DateTime.Now:yyyyMMddHHmmssfff}.png");
                            bmp.Save(file, ImageFormat.Png);
                            results.Add((m, file));
                        }
                    }
                }
                finally
                {
                    foreach (var img in cache.Values) img?.Dispose();
                }

                if (previewDir != null)
                {
                    foreach (var r in results) Log.Write("Preview written: " + r.file);
                    return;
                }

                // 4. Apply. Fill + an image that's exactly the monitor's size == pixel-perfect, never tiled.
                //    Even if Windows re-applies the wallpaper before we get a chance to re-render
                //    (e.g. right after docking), Fill degrades gracefully instead of tiling.
                dw.SetPosition(WallpaperPosition.Fill);
                foreach (var (mon, file) in results)
                {
                    try { dw.SetWallpaper(mon.Id, file); }
                    catch (Exception ex) { Log.Write($"SetWallpaper failed for monitor {mon.Index}: {ex.Message}"); }
                }

                // 5. Housekeeping.
                var keep = new HashSet<string>(results.Select(r => r.file), StringComparer.OrdinalIgnoreCase);
                foreach (var f in Directory.GetFiles(Paths.Output))
                    if (!keep.Contains(f)) TryDelete(f);
                state.Rendered = keep.ToList();
                CleanupCopies(state);
                state.Save();
                Log.Write($"Rendered {results.Count} monitor(s): " + string.Join(", ", results.Select(r => $"#{r.mon.Index} {r.mon.Bounds} @{r.mon.Dpi}dpi")));
            }
            finally { Marshal.ReleaseComObject(dw); }
        }

        /// <summary>Put the user's original wallpaper(s) back.</summary>
        public static void Restore()
        {
            var dw = Create();
            try
            {
                var state = State.Load();
                if (state.Default == null && state.Monitors.Count == 0) { Log.Write("Nothing to restore."); return; }
                var monitors = Monitors(dw);
                var first = state.Default ?? state.Monitors[0];
                dw.SetPosition((WallpaperPosition)first.Position);
                foreach (var m in monitors)
                {
                    var o = state.For(m.Id);
                    if (o == null) continue;
                    if (o.SolidColor) { dw.SetBackgroundColor(o.BackgroundColor); continue; }
                    string p = o.RestorePath;
                    if (p != null) dw.SetWallpaper(m.Id, p);
                }
                Log.Write("Restored original wallpaper.");
            }
            finally { Marshal.ReleaseComObject(dw); }
        }

        // -------------------------------------------------------------------------------

        private static OriginalWallpaper Capture(string monitorId, string cur, WallpaperPosition pos, uint bg)
        {
            var o = new OriginalWallpaper { MonitorId = monitorId, Position = (int)pos, BackgroundColor = bg };
            if (string.IsNullOrEmpty(cur) || !File.Exists(cur)) { o.SolidColor = true; return o; }

            o.Path = cur;
            // Keep a private copy. If GDI+ can't decode it (HEIC, JXR, WebP...), fall back to
            // the JPEG Windows transcoded for the desktop – right now that's still the user's image.
            string candidate = cur;
            if (!CanDecode(candidate))
            {
                string transcoded = Path.Combine(Paths.ThemesCache, "TranscodedWallpaper");
                candidate = File.Exists(transcoded) && CanDecode(transcoded) ? transcoded : null;
                if (candidate == null) Log.Write("Cannot decode wallpaper " + cur);
            }
            if (candidate != null)
            {
                try
                {
                    Directory.CreateDirectory(Paths.Sources);
                    var fi = new FileInfo(candidate);
                    string ext = candidate == cur ? Path.GetExtension(cur) : ".jpg";
                    string copy = Path.Combine(Paths.Sources, Hash($"{cur}|{fi.Length}|{fi.LastWriteTimeUtc.Ticks}") + ext);
                    if (!File.Exists(copy)) File.Copy(candidate, copy, true);
                    o.Copy = copy;
                }
                catch (Exception ex) { Log.Write("Could not copy original: " + ex.Message); }
            }
            return o;
        }

        private static OriginalWallpaper Clone(OriginalWallpaper o, string monitorId) => new OriginalWallpaper
        {
            MonitorId = monitorId, Path = o.Path, Copy = o.Copy, Position = o.Position, BackgroundColor = o.BackgroundColor, SolidColor = o.SolidColor,
        };

        private static bool CanDecode(string path)
        {
            try { using (LoadImage(path)) return true; } catch { return false; }
        }

        private static Image LoadImage(string path)
        {
            // Load via a memory copy so we never hold a lock on the user's file.
            var ms = new MemoryStream(File.ReadAllBytes(path));
            var img = Image.FromStream(ms, true, true);
            ApplyExifOrientation(img);
            return img;
        }

        private static void ApplyExifOrientation(Image img)
        {
            const int OrientationId = 0x0112;
            if (!img.PropertyIdList.Contains(OrientationId)) return;
            switch (img.GetPropertyItem(OrientationId).Value[0])
            {
                case 3: img.RotateFlip(RotateFlipType.Rotate180FlipNone); break;
                case 6: img.RotateFlip(RotateFlipType.Rotate90FlipNone); break;
                case 8: img.RotateFlip(RotateFlipType.Rotate270FlipNone); break;
            }
        }

        private static Color ColorFromRef(uint c) => Color.FromArgb(255, (int)(c & 0xFF), (int)((c >> 8) & 0xFF), (int)((c >> 16) & 0xFF));

        private static void CleanupCopies(State s)
        {
            try
            {
                if (!Directory.Exists(Paths.Sources)) return;
                var used = new HashSet<string>(s.Monitors.Select(m => m.Copy).Concat(new[] { s.Default?.Copy }).Where(x => x != null), StringComparer.OrdinalIgnoreCase);
                foreach (var f in Directory.GetFiles(Paths.Sources))
                    if (!used.Contains(f)) TryDelete(f);
            }
            catch { }
        }

        private static void TryDelete(string f) { try { File.Delete(f); } catch { } }

        private static string Hash(string s)
        {
            using (var sha = SHA1.Create())
                return BitConverter.ToString(sha.ComputeHash(Encoding.UTF8.GetBytes(s.ToLowerInvariant()))).Replace("-", "").Substring(0, 16);
        }
    }
}
