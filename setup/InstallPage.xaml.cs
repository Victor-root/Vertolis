using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Windows.Storage.Pickers;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace Vertolis.Setup;

/// <summary>Takes a file from the user, which the usual window then installs.</summary>
internal sealed partial class InstallPage : Page
{
    public static readonly string[] Extensions = [".apk", ".apks", ".apkm", ".xapk"];
    private const double HighlightOpacity = 0.12;

    public InstallPage()
    {
        InitializeComponent();
        Title.Text = Texts.Get("InstallApp");
        Invitation.Text = Texts.Get("DropHere");
        Accepted.Text = Texts.Get("AcceptedFiles");
        Choose.Content = Texts.Get("ChooseFile");
    }

    /// <summary>Installs the apps among these files, each in a window of its own.</summary>
    public static void Install(IEnumerable<string> files)
    {
        foreach (var file in files.Where(IsApp))
        {
            SetupWindow.Open(new Installation(file));
        }
    }

    private static bool IsApp(string file) =>
        Extensions.Contains(Path.GetExtension(file), StringComparer.OrdinalIgnoreCase);

    private async void OnChoose(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker(XamlRoot.ContentIslandEnvironment.AppWindowId);
        foreach (var extension in Extensions)
        {
            picker.FileTypeFilter.Add(extension);
        }
        if (await picker.PickSingleFileAsync() is { } file)
        {
            Install([file.Path]);
        }
    }

    private void OnDragOver(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(StandardDataFormats.StorageItems))
        {
            e.AcceptedOperation = DataPackageOperation.Copy;
            e.DragUIOverride.Caption = Texts.Get("Install");
            Highlight.Opacity = HighlightOpacity;
        }
    }

    private void OnDragLeave(object sender, DragEventArgs e) => Highlight.Opacity = 0;

    private async void OnDrop(object sender, DragEventArgs e)
    {
        Highlight.Opacity = 0;
        var items = await e.DataView.GetStorageItemsAsync();
        Install(items.OfType<StorageFile>().Select(file => file.Path));
    }
}
