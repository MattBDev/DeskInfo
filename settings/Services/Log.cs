namespace DeskInfoSettings.Services;

/// <summary>
/// Appends to DeskInfo's log (<c>%LOCALAPPDATA%\DeskInfo\deskinfo.log</c>), the same file the
/// engine writes, so one file tells the whole story. Logging never throws.
/// </summary>
public static class Log
{
    public static string FilePath { get; } = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DeskInfo", "deskinfo.log");

    private static readonly Lock Gate = new();

    public static void Info(string message) => Write("INFO", message);
    public static void Warn(string message) => Write("WARN", message);
    public static void Error(string message, Exception? e = null) =>
        Write("ERROR", e is null ? message : $"{message}: {e}");

    private static void Write(string level, string message)
    {
        try
        {
            lock (Gate)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
                File.AppendAllText(FilePath, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} [settings] {level} {message}{Environment.NewLine}");
            }
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }
}

/// <summary>Starting a task without awaiting it, without losing its errors.</summary>
public static class TaskExtensions
{
    /// <summary>
    /// Runs <paramref name="task"/> to completion in the background. A failure is logged and
    /// handed to <paramref name="onError"/> (for example to show it), never silently dropped.
    /// </summary>
    public static async void Forget(this Task task, string what, Action<Exception>? onError = null)
    {
        try
        {
            await task;
        }
        catch (Exception e)
        {
            Log.Error($"{what} failed", e);
            onError?.Invoke(e);
        }
    }
}
