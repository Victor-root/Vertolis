using System.Security;
using Windows.Data.Xml.Dom;
using Windows.UI.Notifications;

namespace Vertolis.Setup;

/// <summary>
/// Says where a picture or a video of the phone went, as Windows does for its own: a notification
/// opens the file, and its button the folder.
/// </summary>
internal static class SavedNotice
{
    /// <summary>The installer gives it the name and the icon of Vertolis.</summary>
    private const string Sender = "Vertolis";

    public static void Show(string path, string title, string details, bool isPicture)
    {
        var file = Escaped(new Uri(path).AbsoluteUri);
        var folder = Escaped(new Uri(Path.GetDirectoryName(path) + Path.DirectorySeparatorChar).AbsoluteUri);
        var picture = isPicture ? $"""<image src="{file}"/>""" : "";
        var content = new XmlDocument();
        content.LoadXml($"""
            <toast activationType="protocol" launch="{file}">
                <visual>
                    <binding template="ToastGeneric">
                        <text>{Escaped(title)}</text>
                        <text>{Escaped(details)}</text>
                        {picture}
                    </binding>
                </visual>
                <actions>
                    <action content="{Escaped(Texts.Get("ShowInFolder"))}" activationType="protocol" arguments="{folder}"/>
                </actions>
            </toast>
            """);
        ToastNotificationManager.CreateToastNotifier(Sender).Show(new ToastNotification(content));
    }

    private static string Escaped(string text) => SecurityElement.Escape(text);
}
