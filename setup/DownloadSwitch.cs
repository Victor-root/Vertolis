using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace Vertolis.Setup;

/// <summary>A switch for ARM apps, which first downloads the translator that they need.</summary>
internal sealed class TranslatorSwitch
{
    private const string Terms = "https://developer.android.com/studio/terms";
    private const double DialogSpacing = 12;

    private readonly Action<bool> save;
    private readonly Action<Exception> showFailure;
    private readonly Switch choice;
    private readonly ProgressBar progress = new() { Width = 96, Maximum = 1, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock percentage = new()
    {
        MinWidth = 40,
        TextAlignment = TextAlignment.Right,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly StackPanel activity = new()
    {
        Orientation = Orientation.Horizontal,
        Spacing = 12,
        Visibility = Visibility.Collapsed,
    };
    private CancellationTokenSource download = new();

    public TranslatorSwitch(Action<bool> save, Action<Exception> showFailure)
    {
        this.save = save;
        this.showFailure = showFailure;
        choice = new Switch(Choose);
        AutomationProperties.SetName(choice.Control, Texts.Get("ArmApps"));
        AutomationProperties.SetName(progress, Texts.Get("ArmApps"));
        var cancel = new Button { Content = Texts.Get("Cancel") };
        cancel.Click += (_, _) => download.Cancel();
        activity.Children.Add(progress);
        activity.Children.Add(percentage);
        activity.Children.Add(cancel);
        Control.Children.Add(choice.Control);
        Control.Children.Add(activity);
    }

    public Grid Control { get; } = new();

    /// <summary>A version of Vertolis that needs another translator starts without any.</summary>
    public async void Show(bool isOn)
    {
        try
        {
            choice.Show(isOn && await HasTranslatorAsync());
        }
        catch (Exception e)
        {
            showFailure(e);
        }
    }

    private async void Choose(bool isOn)
    {
        try
        {
            if (!isOn && await TranslatedAppsAsync() is { Count: > 0 } apps && !await ConfirmOffAsync(apps))
            {
                choice.Show(true);
                return;
            }
            if (isOn && !await HasTranslatorAsync())
            {
                choice.Show(false);
                if (!await ConfirmAsync() || !await DownloadAsync())
                {
                    return;
                }
                choice.Show(true);
            }
            save(isOn);
        }
        catch (Exception e)
        {
            choice.Show(false);
            showFailure(e);
        }
    }

    private static async Task<bool> HasTranslatorAsync() =>
        (bool)(await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "has_translator" }))!;

    private static async Task<List<string>> TranslatedAppsAsync() =>
        [.. (await Overview.ReadAsync()).Apps.Where(app => app.Details?.IsTranslated == true).Select(app => app.Label)];

    /// <summary>Android uninstalls these apps when it starts without the translator.</summary>
    private async Task<bool> ConfirmOffAsync(List<string> apps)
    {
        var dialog = new ContentDialog
        {
            XamlRoot = Control.XamlRoot,
            Title = Texts.Get("TranslatorOffQuestion"),
            Content = new TextBlock
            {
                Text = Texts.Get("TranslatorOffWarning", string.Join(", ", apps)),
                TextWrapping = TextWrapping.Wrap,
            },
            PrimaryButtonText = Texts.Get("TurnOffAnyway"),
            CloseButtonText = Texts.Get("Cancel"),
            DefaultButton = ContentDialogButton.Close,
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    private async Task<bool> ConfirmAsync()
    {
        var terms = new Hyperlink { NavigateUri = new Uri(Terms) };
        terms.Inlines.Add(new Run { Text = Texts.Get("TranslatorTerms") });
        var link = new TextBlock();
        link.Inlines.Add(terms);
        var text = new StackPanel { Spacing = DialogSpacing };
        text.Children.Add(new TextBlock { Text = Texts.Get("TranslatorPurpose"), TextWrapping = TextWrapping.Wrap });
        text.Children.Add(new TextBlock { Text = Texts.Get("TranslatorOrigin"), TextWrapping = TextWrapping.Wrap });
        text.Children.Add(link);
        var dialog = new ContentDialog
        {
            XamlRoot = Control.XamlRoot,
            Title = Texts.Get("TranslatorQuestion"),
            Content = text,
            PrimaryButtonText = Texts.Get("AcceptAndDownload"),
            CloseButtonText = Texts.Get("Cancel"),
            DefaultButton = ContentDialogButton.Primary,
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <returns>Whether the user let it end.</returns>
    private async Task<bool> DownloadAsync()
    {
        download = new CancellationTokenSource();
        ShowProgress(0);
        choice.Control.Visibility = Visibility.Collapsed;
        activity.Visibility = Visibility.Visible;
        try
        {
            await using var background = await BackgroundProgram.ConnectAsync();
            await background.SendAsync(new JsonObject { ["type"] = "download_translator" });
            while ((await background.ReceiveAsync(download.Token))["progress"] is { } done)
            {
                ShowProgress((double)done);
            }
            return true;
        }
        catch (OperationCanceledException)
        {
            return false;
        }
        finally
        {
            activity.Visibility = Visibility.Collapsed;
            choice.Control.Visibility = Visibility.Visible;
        }
    }

    private void ShowProgress(double done)
    {
        progress.Value = done;
        percentage.Text = done.ToString("P0");
    }
}
