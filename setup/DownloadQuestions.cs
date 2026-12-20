using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace Vertolis.Setup;

/// <summary>What the user is asked before a <see cref="DownloadSwitch"/> changes.</summary>
internal static class DownloadQuestions
{
    private const string TranslatorTerms = "https://developer.android.com/studio/terms";
    private const string MicroGSite = "https://microg.org";
    private const double Spacing = 12;

    public static Task<bool> TranslatorOnAsync(XamlRoot root) => AskAsync(
        root,
        "TranslatorQuestion",
        [Texts.Get("TranslatorPurpose"), Texts.Get("TranslatorOrigin")],
        (TranslatorTerms, Texts.Get("TranslatorTerms")),
        "AcceptAndDownload",
        ContentDialogButton.Primary);

    /// <summary>Android uninstalls the translated apps when it starts without the translator.</summary>
    public static async Task<bool> TranslatorOffAsync(XamlRoot root)
    {
        var apps = (await Overview.ReadAsync()).Apps
            .Where(app => app.Details?.IsTranslated == true)
            .Select(app => app.Label)
            .ToList();
        return apps.Count == 0 || await AskAsync(
            root,
            "TranslatorOffQuestion",
            [Texts.Get("TranslatorOffWarning", string.Join(", ", apps))],
            null,
            "TurnOffAnyway",
            ContentDialogButton.Close);
    }

    public static Task<bool> MicroGOnAsync(XamlRoot root) => AskAsync(
        root,
        "MicroGQuestion",
        [Texts.Get("MicroGPurpose"), Texts.Get("MicroGLimits")],
        (MicroGSite, Texts.Get("MicroGSite")),
        "Download",
        ContentDialogButton.Primary);

    private static async Task<bool> AskAsync(
        XamlRoot root,
        string title,
        IEnumerable<string> paragraphs,
        (string Address, string Text)? link,
        string accept,
        ContentDialogButton defaultButton)
    {
        var content = new StackPanel { Spacing = Spacing };
        foreach (var paragraph in paragraphs)
        {
            content.Children.Add(new TextBlock { Text = paragraph, TextWrapping = TextWrapping.Wrap });
        }
        if (link is var (address, text))
        {
            var hyperlink = new Hyperlink { NavigateUri = new Uri(address) };
            hyperlink.Inlines.Add(new Run { Text = text });
            var block = new TextBlock();
            block.Inlines.Add(hyperlink);
            content.Children.Add(block);
        }
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            Title = Texts.Get(title),
            Content = content,
            PrimaryButtonText = Texts.Get(accept),
            CloseButtonText = Texts.Get("Cancel"),
            DefaultButton = defaultButton,
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }
}
