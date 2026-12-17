using DeskInfoSettings.Services;
using DeskInfoSettings.Text;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace DeskInfoSettings.Editor;

/// <summary>
/// Picture files the editor shows, read once and kept with their pixel size. Loading is
/// asynchronous (decoding), but putting a picture in the document isn't, so pictures are
/// loaded up front with <see cref="LoadAsync"/> and then opened from memory.
/// </summary>
public sealed class PictureStore
{
    /// <summary>The widest a picture is shown in the editor, so a big logo doesn't take over.</summary>
    public const int MaxEditorWidth = 480;

    private readonly Dictionary<string, (byte[] Bytes, int Width, int Height)?> _files = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>Folder relative picture paths start from (the profile's folder).</summary>
    public string? ProfileDir { get; set; }

    /// <summary>Reads every picture in <paramref name="markup"/> that isn't loaded yet.</summary>
    public async Task LoadAsync(IEnumerable<string> markup)
    {
        var paths = markup.SelectMany(Markup.Parse).OfType<Markup.PicturePiece>().Select(p => p.Picture.Path);
        foreach (var path in paths.Distinct(StringComparer.OrdinalIgnoreCase))
            await LoadAsync(path);
    }

    /// <summary>Reads one picture; false if it can't be read (missing file, unknown format).</summary>
    public async Task<bool> LoadAsync(string path)
    {
        if (_files.TryGetValue(path, out var known)) return known is not null;
        (byte[], int, int)? entry = null;
        try
        {
            var bytes = await File.ReadAllBytesAsync(ProfileFiles.Resolve(path, ProfileDir));
            using var stream = ToStream(bytes);
            var decoder = await BitmapDecoder.CreateAsync(stream);
            entry = (bytes, (int)decoder.OrientedPixelWidth, (int)decoder.OrientedPixelHeight);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException
                                      or NotSupportedException || e.HResult == unchecked((int)0x88982F50))
        {
            Log.Warn($"Picture {path} can't be shown in the editor: {e.Message}");
        }
        _files[path] = entry;
        return entry is not null;
    }

    /// <summary>The picture's natural pixel size, if it loaded.</summary>
    public (int Width, int Height)? SizeOf(string path) =>
        _files.TryGetValue(path, out var e) && e is { } v ? (v.Width, v.Height) : null;

    /// <summary>A stream of the picture and its size in the editor. A missing picture shows as a grey box.</summary>
    public (IRandomAccessStream Stream, int Width, int Height) Open(PictureRef picture)
    {
        if (_files.TryGetValue(picture.Path, out var e) && e is { } v)
        {
            double width = picture.Width > 0 ? picture.Width : v.Width;
            width = Math.Clamp(width, 4, MaxEditorWidth);
            int height = Math.Max(1, (int)Math.Round(width * v.Height / Math.Max(1, v.Width)));
            return (ToStream(v.Bytes), (int)Math.Round(width), height);
        }
        return (ToStream(Convert.FromBase64String(MissingPng)), 32, 32);
    }

    private static InMemoryRandomAccessStream ToStream(byte[] bytes)
    {
        var stream = new InMemoryRandomAccessStream();
        using (var writer = new DataWriter(stream.GetOutputStreamAt(0)))
        {
            writer.WriteBytes(bytes);
            // An in-memory store completes at once; nothing here waits on the UI thread.
            writer.StoreAsync().AsTask().GetAwaiter().GetResult();
            writer.DetachStream();
        }
        stream.Seek(0);
        return stream;
    }

    /// <summary>A 1×1 grey PNG, stretched to a square, for a picture that can't be read.</summary>
    private const string MissingPng =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNoaGj4DwAFhAKAjM1mIwAAAABJRU5ErkJggg==";
}
