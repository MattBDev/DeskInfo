using System.Diagnostics;
using System.Text;
using System.Text.Json;
using DeskInfoSettings.Models;

namespace DeskInfoSettings.Services;

/// <summary>A failed DeskInfo.exe command, with what it printed.</summary>
public sealed class EngineException(string message) : Exception(message);

/// <summary>
/// What the settings window asks DeskInfo.exe to do. The app never draws wallpapers or changes
/// system settings itself: one program does each job (Facade over the engine's command line).
/// </summary>
public interface IEngine
{
    /// <summary>The DeskInfo.exe this app talks to (it may not exist).</summary>
    string ExePath { get; }

    /// <summary>Runs <c>DeskInfo.exe args</c> and returns what it printed. Throws <see cref="EngineException"/>.</summary>
    Task<string> RunAsync(string[] args, string? configPath = null);

    /// <summary>Renders the primary monitor with an unsaved config; returns the PNG bytes.</summary>
    Task<byte[]> PreviewAsync(string configJson);

    Task<IReadOnlyList<string>> FontsAsync();

    /// <summary>(<c>{Token}</c>, description) pairs for the field search.</summary>
    Task<IReadOnlyList<(string Token, string Description)>> TokensAsync();

    /// <summary>Converts a BgInfo file: the config, and notes about what couldn't be converted.</summary>
    Task<(Config Config, IReadOnlyList<string> Notes)> ImportBgiAsync(string bgiPath);
}

/// <summary>Runs the real DeskInfo.exe.</summary>
public sealed class EngineClient : IEngine
{
    private const int TimeoutMs = 60_000;

    public string ExePath { get; } = FindEngine();

    /// <summary>
    /// Which DeskInfo.exe runs the engine commands. When DeskInfo.exe opened the window
    /// (<see cref="Program.HostedByEngine"/>) that's this very exe: the window runs a second copy of itself for previews, fonts and installing, so
    /// the drawing code never loads into the window's process (and a crash there can't take the
    /// window down). In a Debug build started from Visual Studio or <c>dotnet run</c> this exe is
    /// only the windows, so it uses a source checkout's <c>engine\target\debug|release</c>.
    /// </summary>
    private static string FindEngine()
    {
        if (Program.HostedByEngine && Environment.ProcessPath is { } self)
            return self; // DeskInfo.exe loaded this code, so it is the engine.

        string dir = AppContext.BaseDirectory.TrimEnd('\\');
        var candidates = new List<string>();
        for (var d = Directory.GetParent(dir); d is not null; d = d.Parent)
        {
            foreach (var profile in new[] { "debug", "release" })
                candidates.Add(Path.Combine(d.FullName, "engine", "target", profile, "DeskInfo.exe"));
        }
        // Never a bare "DeskInfo.exe": Windows would find this exe first and run it as the engine.
        return candidates.FirstOrDefault(File.Exists) ?? candidates.FirstOrDefault() ?? "";
    }

    public async Task<string> RunAsync(string[] args, string? configPath = null)
    {
        if (!File.Exists(ExePath))
        {
            throw new EngineException(
                "The engine wasn't found (a Debug build of the windows looks in engine\\target). " +
                "Build it with `cargo build` in the engine folder, or publish the whole app (see docs/guide/09-one-program.md).");
        }
        var info = new ProcessStartInfo(ExePath)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (var a in args) info.ArgumentList.Add(a);
        if (configPath is not null)
        {
            info.ArgumentList.Add("--config");
            info.ArgumentList.Add(configPath);
        }
        using var process = Process.Start(info) ?? throw new EngineException($"Couldn't start {ExePath}.");
        var stdout = process.StandardOutput.ReadToEndAsync();
        var stderr = process.StandardError.ReadToEndAsync();
        using var timeout = new CancellationTokenSource(TimeoutMs);
        try
        {
            await process.WaitForExitAsync(timeout.Token);
        }
        catch (OperationCanceledException)
        {
            process.Kill(entireProcessTree: true);
            throw new EngineException($"DeskInfo.exe didn't finish within {TimeoutMs / 1000} s.");
        }
        string output = (await stdout).Trim();
        string error = (await stderr).Trim();
        if (process.ExitCode != 0)
        {
            Log.Warn($"DeskInfo.exe {string.Join(' ', info.ArgumentList)} exited {process.ExitCode}: {error}");
            throw new EngineException(error.Length > 0 ? error : output.Length > 0 ? output : "DeskInfo reported an error. See the log.");
        }
        return output;
    }

    public async Task<byte[]> PreviewAsync(string configJson)
    {
        string dir = Path.Combine(Path.GetTempPath(), "DeskInfo-settings");
        Directory.CreateDirectory(dir);
        // One file pair per call, so an older preview still running can't overwrite a newer one.
        string id = Guid.NewGuid().ToString("N")[..8];
        string cfg = Path.Combine(dir, $"preview-{id}.json");
        string png = Path.Combine(dir, $"preview-{id}.png");
        await File.WriteAllTextAsync(cfg, configJson);
        try
        {
            await RunAsync(["--preview", "--monitor", "primary", "--out", png], cfg);
            return await File.ReadAllBytesAsync(png);
        }
        finally
        {
            TryDelete(cfg);
            TryDelete(png);
        }
    }

    public async Task<IReadOnlyList<string>> FontsAsync() =>
        (await RunAsync(["--fonts"])).Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);

    public async Task<IReadOnlyList<(string Token, string Description)>> TokensAsync()
    {
        using var doc = JsonDocument.Parse(await RunAsync(["--tokens", "--json"]));
        var list = new List<(string, string)>();
        if (doc.RootElement.TryGetProperty("tokens", out var tokens))
        {
            foreach (var t in tokens.EnumerateArray())
                list.Add(("{" + t.GetProperty("name").GetString() + "}", t.GetProperty("description").GetString() ?? ""));
        }
        if (doc.RootElement.TryGetProperty("custom", out var custom))
        {
            foreach (var t in custom.EnumerateArray())
                list.Add((t.GetProperty("syntax").GetString() ?? "", t.GetProperty("description").GetString() ?? ""));
        }
        return list;
    }

    public async Task<(Config Config, IReadOnlyList<string> Notes)> ImportBgiAsync(string bgiPath)
    {
        using var doc = JsonDocument.Parse(await RunAsync(["--import-bgi", bgiPath]));
        var config = Config.FromJson(doc.RootElement.GetProperty("config").GetRawText());
        var notes = doc.RootElement.TryGetProperty("notes", out var n)
            ? n.EnumerateArray().Select(x => x.GetString() ?? "").ToList()
            : [];
        return (config, notes);
    }

    private static void TryDelete(string path)
    {
        try { File.Delete(path); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }
}
