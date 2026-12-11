using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Interop;
using System.Runtime.InteropServices;
using System.Windows.Markup;

namespace Optimize;
internal static class ModernTheme {
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd,int attr,ref int value,int size);
    public static void Apply(Window window) {
        window.SourceInitialized += (_,_) => {
            var h=new WindowInteropHelper(window).Handle;
            int dark=1, round=2, caption=0x252323, border=0x3B3938, text=0xE8E8E8;
            try {
                if(DwmSetWindowAttribute(h,20,ref dark,4)!=0) DwmSetWindowAttribute(h,19,ref dark,4);
                DwmSetWindowAttribute(h,33,ref round,4);
                DwmSetWindowAttribute(h,35,ref caption,4);
                DwmSetWindowAttribute(h,34,ref border,4);
                DwmSetWindowAttribute(h,36,ref text,4);
            } catch (DllNotFoundException) {} catch (EntryPointNotFoundException) {}
        };
        window.Resources.MergedDictionaries.Add((ResourceDictionary)XamlReader.Parse("""
<ResourceDictionary xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
 <Style TargetType="Button">
  <Setter Property="BorderThickness" Value="1"/>
  <Setter Property="MinHeight" Value="40"/>
  <Setter Property="Template">
   <Setter.Value><ControlTemplate TargetType="Button">
    <Border x:Name="frame" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="{TemplateBinding BorderThickness}" CornerRadius="8" Padding="{TemplateBinding Padding}" SnapsToDevicePixels="True">
      <ContentPresenter HorizontalAlignment="{TemplateBinding HorizontalContentAlignment}" VerticalAlignment="Center" RecognizesAccessKey="True"/>
    </Border>
    <ControlTemplate.Triggers>
      <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="frame" Property="Opacity" Value=".86"/><Setter TargetName="frame" Property="BorderBrush" Value="#638274"/></Trigger>
      <Trigger Property="IsPressed" Value="True"><Setter TargetName="frame" Property="Opacity" Value=".68"/></Trigger>
      <Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="frame" Property="BorderBrush" Value="#83DDB0"/></Trigger>
      <Trigger Property="IsEnabled" Value="False"><Setter TargetName="frame" Property="Background" Value="#252B28"/><Setter TargetName="frame" Property="BorderBrush" Value="#333B37"/><Setter Property="Foreground" Value="#7D8982"/></Trigger>
    </ControlTemplate.Triggers>
   </ControlTemplate></Setter.Value>
  </Setter>
 </Style>
 <Style TargetType="CheckBox">
  <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="CheckBox">
   <Grid Width="21" Height="21">
    <Border x:Name="box" BorderBrush="#65766C" BorderThickness="1.4" CornerRadius="5" Background="#171C19"/>
    <Path x:Name="tick" Data="M 5,10 L 9,14 L 16,6" Stroke="#11271B" StrokeThickness="2" StrokeStartLineCap="Round" StrokeEndLineCap="Round" Visibility="Collapsed"/>
   </Grid>
   <ControlTemplate.Triggers>
    <Trigger Property="IsChecked" Value="True"><Setter TargetName="box" Property="Background" Value="#61D997"/><Setter TargetName="box" Property="BorderBrush" Value="#61D997"/><Setter TargetName="tick" Property="Visibility" Value="Visible"/></Trigger>
    <Trigger Property="IsChecked" Value="{x:Null}"><Setter TargetName="box" Property="Background" Value="#426450"/><Setter TargetName="box" Property="BorderBrush" Value="#61D997"/><Setter TargetName="tick" Property="Data" Value="M 5,10 L 16,10"/><Setter TargetName="tick" Property="Stroke" Value="#E8ECE9"/><Setter TargetName="tick" Property="Visibility" Value="Visible"/></Trigger>
    <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="box" Property="BorderBrush" Value="#91E5B8"/></Trigger>
    <Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="box" Property="BorderBrush" Value="#FFFFFF"/></Trigger>
    <Trigger Property="IsEnabled" Value="False"><Setter TargetName="box" Property="Opacity" Value=".45"/></Trigger>
   </ControlTemplate.Triggers>
  </ControlTemplate></Setter.Value></Setter>
 </Style>
 <Style TargetType="ComboBoxItem">
  <Setter Property="Foreground" Value="#E8ECE9"/>
  <Setter Property="Background" Value="Transparent"/>
  <Setter Property="Padding" Value="12,9"/>
  <Setter Property="HorizontalContentAlignment" Value="Stretch"/>
  <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ComboBoxItem">
    <Border x:Name="item" Margin="3,1" Padding="{TemplateBinding Padding}" Background="{TemplateBinding Background}" CornerRadius="5">
      <ContentPresenter VerticalAlignment="Center" HorizontalAlignment="{TemplateBinding HorizontalContentAlignment}"/>
    </Border>
    <ControlTemplate.Triggers>
      <Trigger Property="IsHighlighted" Value="True"><Setter TargetName="item" Property="Background" Value="#34483D"/></Trigger>
      <Trigger Property="IsSelected" Value="True"><Setter TargetName="item" Property="Background" Value="#294637"/><Setter Property="Foreground" Value="#91E5B8"/></Trigger>
      <MultiTrigger><MultiTrigger.Conditions><Condition Property="IsSelected" Value="True"/><Condition Property="IsHighlighted" Value="True"/></MultiTrigger.Conditions><Setter TargetName="item" Property="Background" Value="#3C5848"/></MultiTrigger>
      <Trigger Property="IsEnabled" Value="False"><Setter Property="Foreground" Value="#77837C"/></Trigger>
    </ControlTemplate.Triggers>
  </ControlTemplate></Setter.Value></Setter>
 </Style>
 <Style TargetType="ComboBox">
  <Setter Property="Background" Value="#242B27"/>
  <Setter Property="Foreground" Value="#E8ECE9"/>
  <Setter Property="BorderBrush" Value="#3C4A42"/>
  <Setter Property="BorderThickness" Value="1"/>
  <Setter Property="Padding" Value="12,8"/>
  <Setter Property="MinHeight" Value="38"/>
  <Setter Property="HorizontalContentAlignment" Value="Left"/>
  <Setter Property="VerticalContentAlignment" Value="Center"/>
  <Setter Property="ScrollViewer.VerticalScrollBarVisibility" Value="Auto"/>
  <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ComboBox">
    <Grid SnapsToDevicePixels="True">
      <ToggleButton x:Name="toggle" Focusable="False" ClickMode="Press" IsChecked="{Binding IsDropDownOpen,Mode=TwoWay,RelativeSource={RelativeSource TemplatedParent}}" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="{TemplateBinding BorderThickness}">
        <ToggleButton.Template><ControlTemplate TargetType="ToggleButton">
          <Border x:Name="comboFrame" CornerRadius="8" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="{TemplateBinding BorderThickness}">
            <Grid><Path x:Name="arrow" Data="M 0,0 L 5,5 L 10,0" Stroke="#A8B8AE" StrokeThickness="1.7" StrokeStartLineCap="Round" StrokeEndLineCap="Round" HorizontalAlignment="Right" VerticalAlignment="Center" Margin="0,0,13,0"/></Grid>
          </Border>
          <ControlTemplate.Triggers>
            <Trigger Property="IsMouseOver" Value="True"><Setter TargetName="comboFrame" Property="Background" Value="#2C3830"/><Setter TargetName="comboFrame" Property="BorderBrush" Value="#638274"/></Trigger>
            <Trigger Property="IsChecked" Value="True"><Setter TargetName="comboFrame" Property="BorderBrush" Value="#61D997"/><Setter TargetName="arrow" Property="Data" Value="M 0,5 L 5,0 L 10,5"/><Setter TargetName="arrow" Property="Stroke" Value="#61D997"/></Trigger>
            <Trigger Property="IsEnabled" Value="False"><Setter TargetName="comboFrame" Property="Opacity" Value=".48"/></Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate></ToggleButton.Template>
      </ToggleButton>
      <ContentPresenter x:Name="selection" Margin="12,0,36,0" VerticalAlignment="Center" HorizontalAlignment="{TemplateBinding HorizontalContentAlignment}" Content="{TemplateBinding SelectionBoxItem}" ContentTemplate="{TemplateBinding SelectionBoxItemTemplate}" ContentTemplateSelector="{TemplateBinding ItemTemplateSelector}" IsHitTestVisible="False"/>
      <Popup x:Name="PART_Popup" Placement="Bottom" PlacementTarget="{Binding RelativeSource={RelativeSource TemplatedParent}}" IsOpen="{TemplateBinding IsDropDownOpen}" AllowsTransparency="True" Focusable="False" PopupAnimation="Fade" VerticalOffset="4">
        <Border Background="#1E2521" BorderBrush="#43554A" BorderThickness="1" CornerRadius="8" Padding="2" MinWidth="{Binding ActualWidth,RelativeSource={RelativeSource TemplatedParent}}" MaxHeight="{TemplateBinding MaxDropDownHeight}">
          <ScrollViewer CanContentScroll="True" VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Disabled"><ItemsPresenter KeyboardNavigation.DirectionalNavigation="Contained"/></ScrollViewer>
        </Border>
      </Popup>
    </Grid>
    <ControlTemplate.Triggers>
      <Trigger Property="IsKeyboardFocusWithin" Value="True"><Setter Property="BorderBrush" Value="#61D997"/></Trigger>
      <Trigger Property="IsEnabled" Value="False"><Setter TargetName="selection" Property="Opacity" Value=".5"/></Trigger>
    </ControlTemplate.Triggers>
  </ControlTemplate></Setter.Value></Setter>
 </Style>
 <Style TargetType="ProgressBar">
  <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ProgressBar">
   <Grid ClipToBounds="True">
    <Border x:Name="PART_Track" Background="{TemplateBinding Background}" CornerRadius="5"/>
    <Border x:Name="PART_Indicator" Background="{TemplateBinding Foreground}" CornerRadius="5" HorizontalAlignment="Left"/>
   </Grid>
  </ControlTemplate></Setter.Value></Setter>
 </Style>
 <Style TargetType="ScrollBar">
  <Setter Property="Width" Value="8"/><Setter Property="MinWidth" Value="0"/><Setter Property="Background" Value="Transparent"/>
  <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ScrollBar">
   <Track x:Name="PART_Track" IsDirectionReversed="True" Width="8" HorizontalAlignment="Right">
    <Track.DecreaseRepeatButton><RepeatButton Command="ScrollBar.PageUpCommand" Opacity="0" Focusable="False"/></Track.DecreaseRepeatButton>
    <Track.Thumb><Thumb><Thumb.Template><ControlTemplate TargetType="Thumb"><Border Background="Transparent" Padding="2,0"><Border x:Name="bar" Background="#49574F" CornerRadius="2"/></Border><ControlTemplate.Triggers><Trigger Property="IsMouseOver" Value="True"><Setter TargetName="bar" Property="Background" Value="#708477"/></Trigger><Trigger Property="IsDragging" Value="True"><Setter TargetName="bar" Property="Background" Value="#61D997"/></Trigger></ControlTemplate.Triggers></ControlTemplate></Thumb.Template></Thumb></Track.Thumb>
    <Track.IncreaseRepeatButton><RepeatButton Command="ScrollBar.PageDownCommand" Opacity="0" Focusable="False"/></Track.IncreaseRepeatButton>
   </Track>
  </ControlTemplate></Setter.Value></Setter>
 </Style>
</ResourceDictionary>
"""));
    }
}
