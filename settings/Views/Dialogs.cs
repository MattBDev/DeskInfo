using Microsoft.UI;
using Microsoft.Windows.Storage.Pickers;

namespace DeskInfoSettings.Views;

/// <summary>The Windows file pickers, for the main window (set <see cref="Owner"/> first).</summary>
public static class Dialogs
{
    public static WindowId Owner { get; set; }

    public static readonly string[] ImageTypes =
        [".jpg", ".jpeg", ".png", ".bmp", ".gif", ".tif", ".tiff", ".webp", ".heic", ".jxr"];

    public static async Task<string?> OpenAsync(string title, params string[] types)
    {
        var picker = new FileOpenPicker(Owner) { Title = title };
        foreach (var t in types) picker.FileTypeFilter.Add(t);
        var result = await picker.PickSingleFileAsync();
        return result?.Path;
    }

    public static async Task<string?> SaveAsync(string title, string suggestedName, string typeName, params string[] types)
    {
        var picker = new FileSavePicker(Owner)
        {
            Title = title,
            SuggestedFileName = Path.GetFileNameWithoutExtension(suggestedName),
            DefaultFileExtension = types[0],
        };
        picker.FileTypeChoices.Add(typeName, types.ToList());
        var result = await picker.PickSaveFileAsync();
        return result?.Path;
    }
}
