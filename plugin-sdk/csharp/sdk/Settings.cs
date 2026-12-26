using System.Globalization;

namespace Flint;

/// <summary>
/// What the server's owner can set about the plugin. A <c>static</c> field, or one of the plugin's class, holds each, and is
/// asked whenever it matters, as what the owner changes counts at once:
///
/// <code>
/// static readonly Setting&lt;bool> Welcome = Settings.Toggle("welcome", true, "Greet players who join.");
/// static readonly Setting&lt;int> MostHomes = Settings.Whole("homes.most", 3, 1, 20, "How many homes a player may have.");
///
/// if (Welcome.Value) ...
/// </code>
///
/// <c>homes.most</c> is <c>most</c> in the table <c>[homes]</c> of the file. Flint writes <c>plugins/&lt;id>/config.toml</c>,
/// checks what is put there, and lets operators change it in the game (<c>/plugins settings &lt;id></c>);
/// <see cref="Events.SettingsChange"/> tells of it. The settings are there from <see cref="Plugin.Content"/> and
/// <see cref="Plugin.Enable"/> on, also in jobs and where land is made.
/// </summary>
public static class Settings
{
    /// <summary>All there are, in the order in which they were made.</summary>
    internal static List<Setting> All { get; } = [];

    private static Setting<T> Made<T>(string name, SettingTakes takes, string about, Func<SettingValue, T> read, Func<T, SettingValue> write, bool secret = false)
    {
        All.Add(new Setting(name, takes) { About = about, Secret = secret });
        return new(name, read, write);
    }

    /// <summary>On or off.</summary>
    public static Setting<bool> Toggle(string name, bool initial, string about) =>
        Made(name, new SettingTakes.Toggle(initial), about, v => ((SettingValue.Toggle)v).Value, v => new SettingValue.Toggle(v));

    /// <summary>A number without a point.</summary>
    public static Setting<int> Whole(string name, int initial, string about) => Whole(name, initial, int.MinValue, int.MaxValue, about);

    /// <summary>A number without a point, from <paramref name="least"/> to <paramref name="most"/>.</summary>
    public static Setting<int> Whole(string name, int initial, int least, int most, string about) =>
        Made(name, new SettingTakes.Whole(new WholeSetting(initial) { Least = least == int.MinValue ? null : least, Most = most == int.MaxValue ? null : most }), about,
            v => (int)Math.Clamp(((SettingValue.Whole)v).Value, least, most), v => new SettingValue.Whole(v));

    /// <summary>Any number.</summary>
    public static Setting<double> Number(string name, double initial, string about) => Number(name, new NumberSetting(initial), about);

    /// <summary>A number from <paramref name="least"/> to <paramref name="most"/>.</summary>
    public static Setting<double> Number(string name, double initial, double least, double most, string about) =>
        Number(name, new NumberSetting(initial) { Least = least, Most = most }, about);

    private static Setting<double> Number(string name, NumberSetting takes, string about) =>
        Made(name, new SettingTakes.Number(takes), about, v => ((SettingValue.Number)v).Value, v => new SettingValue.Number(v));

    public static Setting<string> Text(string name, string initial, string about) => Text(name, new SettingTakes.Text(initial), about);

    private static Setting<string> Text(string name, SettingTakes takes, string about, bool secret = false) =>
        Made(name, takes, about, v => ((SettingValue.Text)v).Value, v => new SettingValue.Text(v), secret);

    /// <summary>A password, a token: a text that neither the game nor the log shows. It is empty at first.</summary>
    public static Setting<string> Secret(string name, string about) => Text(name, new SettingTakes.Text(""), about, true);

    /// <summary>One of these words, the first unless the owner says another.</summary>
    public static Setting<string> Choice(string name, string about, params string[] options) =>
        Text(name, new SettingTakes.Choice(new ChoiceSetting(options[0]) { Options = options }), about);

    /// <summary>One of the names of an <c>enum</c>, which the owner sees in lowercase.</summary>
    public static Setting<T> Choice<T>(string name, T initial, string about) where T : struct, Enum
    {
        static string Word(T of) => of.ToString().ToLowerInvariant();
        return Made(name, new SettingTakes.Choice(new ChoiceSetting(Word(initial)) { Options = [.. Enum.GetValues<T>().Select(Word)] }), about,
            v => Enum.Parse<T>(((SettingValue.Text)v).Value, true), v => new SettingValue.Text(Word(v)));
    }

    /// <summary><c>"30s"</c>, <c>"10m"</c>, <c>"1h 30m"</c> or <c>"7d"</c>. Its value is in ticks, 20 a second.</summary>
    public static Setting<int> Time(string name, string initial, string about) =>
        Made(name, new SettingTakes.Time(Ticks(name, initial)), about, v => ((SettingValue.Time)v).Value, v => new SettingValue.Time(v));

    /// <summary>A list of texts.</summary>
    public static Setting<IReadOnlyList<string>> Texts(string name, IReadOnlyList<string> initial, string about) =>
        Made(name, new SettingTakes.Texts(initial), about, v => ((SettingValue.Texts)v).Value, v => new SettingValue.Texts(v));

    /// <summary>Names with a number each, such as prices of items.</summary>
    public static Setting<IReadOnlyDictionary<string, double>> Numbers(string name, IReadOnlyDictionary<string, double> initial, string about) =>
        Made(name, new SettingTakes.Numbers(Pairs(initial)), about, v => Table(((SettingValue.Numbers)v).Value), v => new SettingValue.Numbers(Pairs(v)));

    /// <summary>Names with a text each, such as servers and their addresses.</summary>
    public static Setting<IReadOnlyDictionary<string, string>> Words(string name, IReadOnlyDictionary<string, string> initial, string about) =>
        Made(name, new SettingTakes.Words(Pairs(initial)), about, v => Table(((SettingValue.Words)v).Value), v => new SettingValue.Words(Pairs(v)));

    private static List<(string, T)> Pairs<T>(IReadOnlyDictionary<string, T> table) => [.. table.Select(e => (e.Key, e.Value))];

    private static IReadOnlyDictionary<string, T> Table<T>(IReadOnlyList<(string Name, T Value)> pairs) => pairs.ToDictionary(p => p.Name, p => p.Value);

    private static int Ticks(string name, string time)
    {
        double ticks = 0;
        string text = time.Replace(" ", "");
        for (int at = 0; at < text.Length || at == 0; at++)
        {
            int from = at;
            while (at < text.Length && (char.IsAsciiDigit(text[at]) || text[at] == '.')) at++;
            int unit = at < text.Length ? "tsmhdw".IndexOf(text[at]) : -1;
            if (unit < 0 || !double.TryParse(text.AsSpan(from, at - from), CultureInfo.InvariantCulture, out double many))
            {
                throw new ArgumentException($"the setting {name} is \"{time}\", not a time such as 30s, 10m or 1h 30m");
            }
            ticks += many * ((ReadOnlySpan<int>)[1, 20, 1200, 72_000, 1_728_000, 12_096_000])[unit];
        }
        return (int)Math.Round(ticks);
    }
}

/// <summary>Something that the server's owner can set (<see cref="Settings"/>).</summary>
public sealed class Setting<T>
{
    private readonly Func<SettingValue, T> read;
    private readonly Func<T, SettingValue> write;

    internal Setting(string name, Func<SettingValue, T> read, Func<T, SettingValue> write) => (Name, this.read, this.write) = (name, read, write);

    /// <summary>What the owner calls it.</summary>
    public string Name { get; }

    /// <summary>What it is now. What is put there is in the owner's file, too; it is an error if it cannot be that.</summary>
    public T Value
    {
        get => read(Server.GetSetting(Name) ?? throw new InvalidOperationException($"the setting {Name} is not known yet: they are there from Content and Enable on, and those in fields of other classes only if the fields are static"));
        set => Server.SetSetting(Name, write(value));
    }

    public static implicit operator T(Setting<T> of) => of.Value;

    public override string ToString() => $"{Value}";
}
