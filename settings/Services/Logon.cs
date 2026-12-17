using Microsoft.Win32;

namespace DeskInfoSettings.Services;

/// <summary>Reads DeskInfo's "run at logon" entry. Changing it is the engine's job (<c>--install</c>).</summary>
public static class Logon
{
    /// <summary>The command line DeskInfo registered to run at logon, or null.</summary>
    public static string? RunCommand()
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");
        return key?.GetValue("DeskInfo") as string;
    }
}
