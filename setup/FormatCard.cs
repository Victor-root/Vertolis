using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Vertolis.Setup;

/// <summary>A choice of screen. The chosen one is filled with the accent, under white text.</summary>
internal sealed class FormatCard
{
    private const double HintOpacity = 0.82;
    /// <summary>The one of the other cards of the window, OverlayCornerRadius in Windows.</summary>
    private const double CardRadius = 8;

    private readonly Border fill = new() { Padding = new Thickness(14, 9, 14, 10) };
    private readonly TextBlock title;
    private readonly TextBlock hint;
    private bool isChosen;
    private bool isPressed;

    public FormatCard(Format choice, Action chosen)
    {
        title = new TextBlock { Text = choice.Title };
        hint = new TextBlock { Text = choice.Screen, Style = (Style)Application.Current.Resources["HintStyle"] };
        fill.Child = new StackPanel { Children = { title, hint } };
        Control = new Button
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Stretch,
            Padding = new Thickness(0),
            Content = fill,
        };
        Control.CornerRadius = new CornerRadius(CardRadius);
        fill.CornerRadius = Control.CornerRadius;
        Control.Click += (_, _) => chosen();
        AutomationProperties.SetName(Control, choice.Title);
        // The button keeps these for itself, and its own colors are hidden under the fill.
        Control.AddHandler(UIElement.PointerEnteredEvent, new PointerEventHandler((_, _) => Paint()), true);
        Control.AddHandler(UIElement.PointerExitedEvent, new PointerEventHandler((_, _) => Leave()), true);
        Control.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => Press(true)), true);
        Control.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => Press(false)), true);
        Control.AddHandler(UIElement.PointerCaptureLostEvent, new PointerEventHandler((_, _) => Press(false)), true);
    }

    public Button Control { get; }

    public bool IsChosen
    {
        set
        {
            isChosen = value;
            if (!value)
            {
                Control.ClearValue(Microsoft.UI.Xaml.Controls.Control.BorderBrushProperty);
                title.ClearValue(TextBlock.ForegroundProperty);
                hint.ClearValue(TextBlock.ForegroundProperty);
                hint.Opacity = 1;
            }
            else
            {
                Control.BorderBrush = new SolidColorBrush(Colors.Transparent);
                title.Foreground = hint.Foreground = new SolidColorBrush(Colors.White);
                hint.Opacity = HintOpacity;
            }
            AutomationProperties.SetItemStatus(Control, value ? Texts.Get("Chosen") : "");
            Paint();
        }
    }

    private void Leave()
    {
        isPressed = false;
        Paint(isOver: false);
    }

    private void Press(bool pressed)
    {
        isPressed = pressed;
        Paint();
    }

    private void Paint(bool isOver = true)
    {
        var name = !isChosen ? null : isPressed ? "ChosenFillPressed" : isOver && Control.IsPointerOver ? "ChosenFillPointerOver" : "ChosenFill";
        fill.Background = name is null ? null : (Brush)Application.Current.Resources[name];
    }
}
