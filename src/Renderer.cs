using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Linq;

namespace DeskInfo
{
    internal sealed class InfoBlock
    {
        public string Title;
        public List<KeyValuePair<string, string>> Rows = new List<KeyValuePair<string, string>>();
    }

    /// <summary>
    /// Produces one bitmap per monitor at that monitor's exact native pixel size.
    /// Because the image is already the right size, Windows never needs to tile,
    /// shrink or stretch it – which is what goes wrong with BgInfo on mixed displays.
    /// </summary>
    internal static class Renderer
    {
        public static Bitmap Render(Config cfg, int width, int height, uint dpi, Rectangle workArea,
                                    Image source, WallpaperPosition sourcePosition, Color background, InfoBlock info,
                                    Rectangle spanBounds)
        {
            var bmp = new Bitmap(width, height, PixelFormat.Format32bppArgb);
            using (var g = Graphics.FromImage(bmp))
            {
                g.Clear(background);
                g.CompositingQuality = CompositingQuality.HighQuality;
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                g.SmoothingMode = SmoothingMode.AntiAlias;

                if (source != null)
                {
                    if (sourcePosition == WallpaperPosition.Span)
                        // Span: lay the image across the whole virtual desktop; this monitor shows its slice.
                        DrawWallpaper(g, source, WallpaperPosition.Fill, spanBounds);
                    else
                        DrawWallpaper(g, source, sourcePosition, new Rectangle(0, 0, width, height));
                }
                if (info != null) DrawInfo(g, cfg, dpi, workArea, info);
            }
            return bmp;
        }

        // ------------------------------------------------------------------ wallpaper

        private static void DrawWallpaper(Graphics g, Image img, WallpaperPosition pos, Rectangle area)
        {
            float iw = img.Width, ih = img.Height;
            float w = area.Width, h = area.Height, ox = area.Left, oy = area.Top;
            using (var attrs = new ImageAttributes())
            {
                // Avoids the faint 1px border GDI+ leaves when scaling to the edge.
                attrs.SetWrapMode(WrapMode.TileFlipXY);
                RectangleF dest;
                switch (pos)
                {
                    case WallpaperPosition.Tile:
                        using (var brush = new TextureBrush(img, WrapMode.Tile))
                            g.FillRectangle(brush, area);
                        return;
                    case WallpaperPosition.Center:
                        dest = new RectangleF((w - iw) / 2f, (h - ih) / 2f, iw, ih);
                        break;
                    case WallpaperPosition.Stretch:
                        dest = new RectangleF(0, 0, w, h);
                        break;
                    case WallpaperPosition.Fit:
                    {
                        float s = Math.Min(w / iw, h / ih);
                        dest = new RectangleF((w - iw * s) / 2f, (h - ih * s) / 2f, iw * s, ih * s);
                        break;
                    }
                    default: // Fill: cover the screen, crop the overflow, keep aspect ratio.
                    {
                        float s = Math.Max(w / iw, h / ih);
                        dest = new RectangleF((w - iw * s) / 2f, (h - ih * s) / 2f, iw * s, ih * s);
                        break;
                    }
                }
                dest.Offset(ox, oy);
                var pts = new[] { dest.Location, new PointF(dest.Right, dest.Top), new PointF(dest.Left, dest.Bottom) };
                g.DrawImage(img, pts, new RectangleF(0, 0, iw, ih), GraphicsUnit.Pixel, attrs);
            }
        }

        // ------------------------------------------------------------------ text

        private static void DrawInfo(Graphics g, Config cfg, uint dpi, Rectangle work, InfoBlock info)
        {
            float scale = dpi / 96f;
            float Px(float dip) => dip * scale;

            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
            var fmt = (StringFormat)StringFormat.GenericTypographic.Clone();
            fmt.FormatFlags |= StringFormatFlags.MeasureTrailingSpaces | StringFormatFlags.NoWrap;

            // Font sizes are in points at 100% scaling; convert to device pixels for this monitor.
            using (var titleFont = MakeFont(cfg.Font, cfg.TitleFontSize * dpi / 72f, FontStyle.Bold))
            using (var labelFont = MakeFont(cfg.Font, cfg.FontSize * dpi / 72f, FontStyle.Regular))
            using (var valueFont = MakeFont(cfg.Font, cfg.FontSize * dpi / 72f, FontStyle.Bold))
            using (var titleBrush = new SolidBrush(Config.ParseColor(cfg.TitleColor, Color.White)))
            using (var labelBrush = new SolidBrush(Config.ParseColor(cfg.LabelColor, Color.Gainsboro)))
            using (var valueBrush = new SolidBrush(Config.ParseColor(cfg.ValueColor, Color.White)))
            using (var shadowBrush = new SolidBrush(Color.FromArgb(150, 0, 0, 0)))
            {
                float lineH = valueFont.GetHeight(g) * 1.2f;
                float colGap = Px(18);
                float pad = Px(cfg.PanelPadding);

                // ---- measure
                bool hasTitle = !string.IsNullOrWhiteSpace(info.Title);
                SizeF titleSize = hasTitle ? g.MeasureString(info.Title, titleFont, PointF.Empty, fmt) : SizeF.Empty;
                float titleH = hasTitle ? titleFont.GetHeight(g) * 1.15f + Px(6) : 0;

                float labelW = 0, valueW = 0, rowsH = 0;
                var layout = new List<(string label, string[] values)>();
                foreach (var row in info.Rows)
                {
                    var values = row.Value.Replace("\r", "").Split('\n');
                    layout.Add((row.Key, values));
                    labelW = Math.Max(labelW, g.MeasureString(row.Key ?? "", labelFont, PointF.Empty, fmt).Width);
                    foreach (var v in values) valueW = Math.Max(valueW, g.MeasureString(v, valueFont, PointF.Empty, fmt).Width);
                    rowsH += lineH * values.Length;
                }

                float contentW = Math.Max(titleSize.Width, layout.Count > 0 ? labelW + colGap + valueW : 0);
                float contentH = titleH + rowsH;
                float panelW = contentW + pad * 2, panelH = contentH + pad * 2;

                // Never wider/taller than the work area.
                float margin = Px(cfg.Margin);
                panelW = Math.Min(panelW, work.Width - margin * 2);
                panelH = Math.Min(panelH, work.Height - margin * 2);

                // ---- place (relative to the work area, so we never sit under the taskbar)
                float x, y;
                string pos = (cfg.Position ?? "TopRight").Trim().ToLowerInvariant();
                x = pos.EndsWith("left") ? work.Left + margin
                  : pos == "center" ? work.Left + (work.Width - panelW) / 2f
                  : work.Right - margin - panelW;
                y = pos.StartsWith("bottom") ? work.Bottom - margin - panelH
                  : pos == "center" ? work.Top + (work.Height - panelH) / 2f
                  : work.Top + margin;

                var panel = new RectangleF(x, y, panelW, panelH);
                var panelColor = Config.ParseColor(cfg.PanelColor, Color.Transparent);
                if (panelColor.A > 0)
                {
                    using (var path = RoundedRect(panel, Px(cfg.PanelCornerRadius)))
                    using (var b = new SolidBrush(panelColor))
                        g.FillPath(b, path);
                }

                g.SetClip(panel);
                float shadow = Math.Max(1f, scale);
                void Text(string s, Font f, Brush b, float tx, float ty)
                {
                    if (cfg.TextShadow) g.DrawString(s, f, shadowBrush, tx + shadow, ty + shadow, fmt);
                    g.DrawString(s, f, b, tx, ty, fmt);
                }

                float cx = x + pad, cy = y + pad;
                if (hasTitle)
                {
                    Text(info.Title, titleFont, titleBrush, cx, cy);
                    cy += titleH;
                }
                foreach (var (label, values) in layout)
                {
                    Text(label ?? "", labelFont, labelBrush, cx, cy);
                    foreach (var v in values)
                    {
                        Text(v, valueFont, valueBrush, cx + labelW + colGap, cy);
                        cy += lineH;
                    }
                }
                g.ResetClip();
            }
        }

        private static Font MakeFont(string family, float pixelSize, FontStyle style)
        {
            try
            {
                var f = new Font(family, pixelSize, style, GraphicsUnit.Pixel);
                if (string.Equals(f.Name, family, StringComparison.OrdinalIgnoreCase)) return f;
                f.Dispose();
            }
            catch { }
            return new Font(FontFamily.GenericSansSerif, pixelSize, style, GraphicsUnit.Pixel);
        }

        private static GraphicsPath RoundedRect(RectangleF r, float radius)
        {
            var p = new GraphicsPath();
            float d = Math.Min(radius * 2, Math.Min(r.Width, r.Height));
            if (d <= 0.5f) { p.AddRectangle(r); return p; }
            p.AddArc(r.Left, r.Top, d, d, 180, 90);
            p.AddArc(r.Right - d, r.Top, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            p.AddArc(r.Left, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        public static InfoBlock BuildInfo(Config cfg, SystemInfo si)
        {
            var block = new InfoBlock { Title = si.Expand(cfg.Title) };
            foreach (var line in cfg.Lines ?? Enumerable.Empty<InfoLine>())
            {
                string v = si.Expand(line?.Value);
                if (cfg.HideEmptyLines && string.IsNullOrWhiteSpace(v)) continue;
                block.Rows.Add(new KeyValuePair<string, string>(line?.Label ?? "", v));
            }
            return block;
        }
    }
}
