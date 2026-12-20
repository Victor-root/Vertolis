using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>A switch for something that does not come with Vertolis, which it first downloads.</summary>
internal sealed class DownloadSwitch
{
    private readonly string download;
    private readonly Func<XamlRoot, Task<bool>> confirmOn;
    private readonly Func<XamlRoot, Task<bool>>? confirmOff;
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
    private CancellationTokenSource cancellation = new();

    /// <param name="download">What the background program knows it by.</param>
    /// <param name="confirmOn">Whether the user wants it, before it is downloaded.</param>
    /// <param name="confirmOff">Whether the user still wants it off, once told what that costs.</param>
    public DownloadSwitch(
        string download,
        string name,
        Func<XamlRoot, Task<bool>> confirmOn,
        Func<XamlRoot, Task<bool>>? confirmOff,
        Action<bool> save,
        Action<Exception> showFailure)
    {
        this.download = download;
        this.confirmOn = confirmOn;
        this.confirmOff = confirmOff;
        this.save = save;
        this.showFailure = showFailure;
        choice = new Switch(Choose);
        AutomationProperties.SetName(choice.Control, name);
        AutomationProperties.SetName(progress, name);
        var cancel = new Button { Content = Texts.Get("Cancel") };
        cancel.Click += (_, _) => cancellation.Cancel();
        activity.Children.Add(progress);
        activity.Children.Add(percentage);
        activity.Children.Add(cancel);
        Control.Children.Add(choice.Control);
        Control.Children.Add(activity);
    }

    public Grid Control { get; } = new();

    /// <summary>A version of Vertolis that needs another download starts without any.</summary>
    public async void Show(bool isOn)
    {
        try
        {
            choice.Show(isOn && await IsDownloadedAsync());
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
            if (!isOn && confirmOff is not null && !await confirmOff(Control.XamlRoot))
            {
                choice.Show(true);
                return;
            }
            if (isOn && !await IsDownloadedAsync())
            {
                choice.Show(false);
                if (!await confirmOn(Control.XamlRoot) || !await DownloadAsync())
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

    private async Task<bool> IsDownloadedAsync() =>
        (bool)(await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "is_downloaded", ["download"] = download }))!;

    /// <returns>Whether the user let it end.</returns>
    private async Task<bool> DownloadAsync()
    {
        cancellation = new CancellationTokenSource();
        ShowProgress(0);
        choice.Control.Visibility = Visibility.Collapsed;
        activity.Visibility = Visibility.Visible;
        try
        {
            await using var background = await BackgroundProgram.ConnectAsync();
            await background.SendAsync(new JsonObject { ["type"] = "download", ["download"] = download });
            while ((await background.ReceiveAsync(cancellation.Token))["progress"] is { } done)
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
