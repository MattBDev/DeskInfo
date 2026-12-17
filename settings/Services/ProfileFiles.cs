using System.Text.Json;
using DeskInfoSettings.Models;
using DeskInfoSettings.Text;

namespace DeskInfoSettings.Services;

/// <summary>Opening and saving profiles (config files), and keeping their pictures with them.</summary>
/// <remarks>
/// A profile refers to its pictures with <c>{picture:path}</c> tokens, and should be copyable to
/// another PC together with them, so:
/// <list type="bullet">
/// <item>A picture inside the profile's folder is stored as a relative path.</item>
/// <item>Pictures from a BgInfo import wait in DeskInfo's pictures folder until the profile is
/// saved; then they're copied next to it.</item>
/// <item>The preview runs on a copy in a temporary folder, so it gets full paths.</item>
/// </list>
/// </remarks>
public sealed class ProfileFiles(IEngine engine)
{
    /// <summary>Where pictures imported from BgInfo files wait (the engine uses the same folder).</summary>
    public static string ImportDir { get; } = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DeskInfo", "pictures");

    public static bool IsBgi(string path) => Path.GetExtension(path).Equals(".bgi", StringComparison.OrdinalIgnoreCase);

    /// <summary>Where a profile opened from <paramref name="path"/> is saved: a .bgi is never overwritten.</summary>
    public static string ProfilePath(string path) => IsBgi(path) ? Path.ChangeExtension(path, ".json") : path;

    /// <summary>The config to edit when none is given: same rule as the engine.</summary>
    public string DefaultConfigPath()
    {
        string portable = Path.Combine(Path.GetDirectoryName(engine.ExePath) ?? "", "config.json");
        if (File.Exists(portable)) return portable;
        return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "DeskInfo", "config.json");
    }

    /// <summary>The result of opening a file: the config, and a message to show if any.</summary>
    public sealed record Opened(Config Config, bool Imported, string? Message);

    public async Task<Opened> OpenAsync(string path)
    {
        if (IsBgi(path))
        {
            try
            {
                var (config, notes) = await engine.ImportBgiAsync(path);
                string message = $"Imported {path} from BgInfo. Check it, then save: it's saved as {ProfilePath(path)}, and the .bgi file isn't changed.";
                foreach (var note in notes) message += "\n• " + note;
                return new Opened(config, true, message);
            }
            catch (EngineException e)
            {
                return new Opened(new Config(), true, $"Couldn't read {path}: {e.Message} Showing defaults.");
            }
        }
        if (!File.Exists(path)) return new Opened(new Config(), false, null);
        try
        {
            return new Opened(Config.FromJson(await File.ReadAllTextAsync(path)), false, null);
        }
        catch (JsonException e)
        {
            Log.Warn($"{path} isn't valid JSON: {e.Message}");
            return new Opened(new Config(), false, $"{path} isn't valid JSON ({e.Message}). Showing defaults.");
        }
    }

    /// <summary>
    /// Writes <paramref name="config"/> to <paramref name="path"/>, first copying imported
    /// pictures next to it. Returns problems worth telling the user (the save still happened).
    /// </summary>
    public async Task<IReadOnlyList<string>> SaveAsync(Config config, string path)
    {
        string dir = Path.GetDirectoryName(Path.GetFullPath(path))!;
        Directory.CreateDirectory(dir);
        var problems = KeepWithProfile(config, dir);
        await File.WriteAllTextAsync(path, config.ToJson());
        Log.Info($"Saved {path}");
        return problems;
    }

    /// <summary><paramref name="path"/> as it should be stored: relative if it's inside <paramref name="profileDir"/>.</summary>
    public static string StoredPath(string path, string? profileDir)
    {
        if (profileDir is null) return path;
        string full = Path.GetFullPath(path);
        string dir = Path.GetFullPath(profileDir).TrimEnd('\\') + "\\";
        return full.StartsWith(dir, StringComparison.OrdinalIgnoreCase) ? full[dir.Length..] : path;
    }

    /// <summary>A file path for a picture token: environment variables filled in, relative ones from the profile's folder.</summary>
    public static string Resolve(string path, string? profileDir)
    {
        string expanded = Environment.ExpandEnvironmentVariables(path);
        return profileDir is not null && !Path.IsPathRooted(expanded) ? Path.Combine(profileDir, expanded) : expanded;
    }

    /// <summary>A copy of the config with every relative picture path made full, for the preview.</summary>
    public static Config ForPreview(Config config, string? profileDir)
    {
        var copy = config.Clone();
        if (profileDir is not null)
        {
            EachPicture(copy, p => !p.Path.Contains('%') && !Path.IsPathRooted(p.Path)
                ? p with { Path = Path.Combine(profileDir, p.Path) }
                : p);
        }
        return copy;
    }

    private static List<string> KeepWithProfile(Config config, string profileDir)
    {
        var problems = new List<string>();
        string waiting = Path.GetFullPath(ImportDir).TrimEnd('\\');
        EachPicture(config, p =>
        {
            if (!Path.IsPathRooted(p.Path)) return p;
            if (string.Equals(Path.GetDirectoryName(Path.GetFullPath(p.Path)), waiting, StringComparison.OrdinalIgnoreCase))
            {
                string name = Path.GetFileName(p.Path);
                string target = Path.Combine(profileDir, name);
                try
                {
                    // Same name means same picture: the importer names them by their contents.
                    if (!File.Exists(target)) File.Copy(p.Path, target);
                    return p with { Path = name };
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    problems.Add($"{p.Path} couldn't be copied next to the profile.");
                    return p;
                }
            }
            return p with { Path = StoredPath(p.Path, profileDir) };
        });
        return problems;
    }

    private static void EachPicture(Config config, Func<PictureRef, PictureRef> change)
    {
        config.Title = Markup.MapPictures(config.Title, change);
        foreach (var line in config.Lines)
        {
            line.Label = Markup.MapPictures(line.Label, change);
            line.Value = Markup.MapPictures(line.Value, change);
        }
    }
}
