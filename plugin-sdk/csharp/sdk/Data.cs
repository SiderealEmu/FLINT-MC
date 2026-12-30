using System.Collections;
using System.Runtime.CompilerServices;
using System.Text;

namespace Flint;

/// <summary>The server's log. (<see cref="Console"/> writes there as well.)</summary>
public static class Log
{
    public static void Debug(string message) => Server.Log(LogLevel.Debug, message);

    public static void Info(string message) => Server.Log(LogLevel.Info, message);

    public static void Warn(string message) => Server.Log(LogLevel.Warn, message);

    public static void Error(string message) => Server.Log(LogLevel.Error, message);

    /// <summary>With where it happened, and why.</summary>
    public static void Error(string message, Exception e) => Error($"{message}: {Entry.Told(e)}");
}

/// <summary>The plugin's own small store of texts by their names, which stays when the server stops.</summary>
public static class Storage
{
    /// <summary>What is kept under a name, or null.</summary>
    public static string? Get(string name) => Server.StorageGet(name);

    /// <summary>A whole number that is kept under a name, or something else if there is none.</summary>
    public static int Get(string name, int otherwise) => int.TryParse(Get(name), out int kept) ? kept : otherwise;

    public static void Set(string name, string value) => Server.StorageSet(name, value);

    public static void Set(string name, int value) => Set(name, value.ToString());

    public static void Delete(string name) => Server.StorageDelete(name);

    /// <summary>The names there are that begin with this.</summary>
    public static IReadOnlyList<string> Names(string beginning = "") => Server.StorageKeys(beginning);
}

/// <summary>
/// The plugin's own SQLite database. What stands in braces is handed over as a value, never as a part of the SQL, so it can
/// be anything, also what a player typed:
///
/// <code>
/// Db.Execute($"INSERT INTO homes (owner, name, x) VALUES ({player.Uuid}, {name}, {pos.X})");
/// foreach (var home in Db.Query($"SELECT name, x FROM homes WHERE owner = {player.Uuid}"))
///     player.SendMessage($"{home.Text("name")} is at {home.Whole("x")}");
/// </code>
///
/// Or with question marks: <c>Db.Execute("DELETE FROM homes WHERE name = ?", name)</c>. Values are texts, numbers, true and
/// false, bytes or null.
/// </summary>
public static class Db
{
    /// <summary>Changes something. Returns how many rows it changed.</summary>
    public static long Execute(Sql sql) => Server.DbExecute(sql.Text, sql.Values);

    /// <inheritdoc cref="Execute(Sql)"/>
    public static long Execute(string sql, params object?[] values) => Server.DbExecute(sql, [.. values.Select(Value)]);

    public static IReadOnlyList<DbRow> Query(Sql sql) => Rows(Server.DbQuery(sql.Text, sql.Values));

    public static IReadOnlyList<DbRow> Query(string sql, params object?[] values) => Rows(Server.DbQuery(sql, [.. values.Select(Value)]));

    /// <summary>Several statements without values, such as those that make the tables.</summary>
    public static void Batch(string sql) => Server.DbBatch(sql);

    /// <summary>The number SQLite gave the row that was inserted last.</summary>
    public static long LastInsertId => Server.DbLastInsertId();

    /// <summary>All or nothing: if <paramref name="work"/> throws something, nothing of what it did to the database stays. (It cannot wait.)</summary>
    public static void Transaction(Action work)
    {
        Batch("BEGIN");
        try
        {
            work();
        }
        catch
        {
            Batch("ROLLBACK");
            throw;
        }
        Batch("COMMIT");
    }

    private static List<DbRow> Rows(DbRows found)
    {
        var columns = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        for (int i = 0; i < found.Columns.Count; i++) columns.TryAdd(found.Columns[i], i);
        return [.. found.Rows.Select(r => new DbRow(columns, r))];
    }

    internal static DbValue Value(object? of) => of switch
    {
        null => DbValue.Null,
        DbValue value => value,
        string text => new DbValue.Text(text),
        bool yes => new DbValue.Integer(yes ? 1 : 0),
        int or long or short or byte or sbyte or ushort or uint => new DbValue.Integer(Convert.ToInt64(of)),
        float or double => new DbValue.Real(Convert.ToDouble(of)),
        byte[] bytes => new DbValue.Blob(bytes),
        _ => throw new ArgumentException($"the database takes texts, numbers, true and false, bytes and null, not {of.GetType().Name}"),
    };
}

/// <summary>SQL with values in braces (<see cref="Db"/>). The compiler makes this of a text with a <c>$</c>.</summary>
[InterpolatedStringHandler]
public sealed class Sql(int literal, int values)
{
    private readonly StringBuilder text = new(literal + values);

    internal List<DbValue> Values { get; } = new(values);
    internal string Text => text.ToString();

    public void AppendLiteral(string part) => text.Append(part);

    public void AppendFormatted(object? value)
    {
        Values.Add(Db.Value(value));
        text.Append('?');
    }
}

/// <summary>A row of what the database found. Its columns go by their names, or by their places from 0.</summary>
public sealed class DbRow : IReadOnlyList<DbValue>
{
    private readonly Dictionary<string, int> columns;
    private readonly IReadOnlyList<DbValue> values;

    internal DbRow(Dictionary<string, int> columns, IReadOnlyList<DbValue> values) => (this.columns, this.values) = (columns, values);

    public DbValue this[int column] => values[column];

    public DbValue this[string column] => columns.TryGetValue(column, out int i) ? values[i] : throw new ArgumentException($"there is no column {column}, only {string.Join(", ", columns.Keys)}");

    public int Count => values.Count;

    public IEnumerator<DbValue> GetEnumerator() => values.GetEnumerator();

    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();

    public bool IsNull(string column) => this[column] == DbValue.Null;

    private Exception Wrong(string column, string kind) => new InvalidCastException($"{column} is {this[column]}, not {kind}");

    public string Text(string column) => this[column] is DbValue.Text text ? text.Value : throw Wrong(column, "a text");

    public int Whole(string column) => checked((int)Long(column));

    public long Long(string column) => this[column] is DbValue.Integer whole ? whole.Value : throw Wrong(column, "a whole number");

    public double Number(string column) => this[column] switch
    {
        DbValue.Real real => real.Value,
        DbValue.Integer whole => whole.Value,
        _ => throw Wrong(column, "a number"),
    };

    /// <summary>True and false are kept as 1 and 0.</summary>
    public bool YesNo(string column) => Long(column) != 0;

    public byte[] Bytes(string column) => this[column] is DbValue.Blob blob ? blob.Value : throw Wrong(column, "bytes");
}

/// <summary>The files in the project's folder <c>resources</c>, which are inside the plugin.</summary>
public static class Resources
{
    /// <summary>A file, such as <c>"ruby.png"</c> or <c>"sounds/ping.ogg"</c>.</summary>
    public static byte[] Bytes(string name)
    {
        using var file = Entry.Own.GetManifestResourceStream(name) ?? throw new FileNotFoundException($"there is no file {name} in the folder resources");
        byte[] all = new byte[file.Length];
        file.ReadExactly(all);
        return all;
    }

    public static string Text(string name) => Encoding.UTF8.GetString(Bytes(name));

    /// <summary>The names of all of them.</summary>
    public static IReadOnlyList<string> Names => Entry.Own.GetManifestResourceNames();
}

/// <summary>
/// Words in braces that stand for something: <c>Hello {player}, you have {bank.balance}!</c>
///
/// Fill in only what an owner or a plugin wrote, never what a player typed: a player could ask about others that way.
/// </summary>
public static class Words
{
    /// <summary>
    /// What a word stands for, or null for nothing. <paramref name="detail"/> is what stood behind a colon
    /// (<c>{bank.richest:3}</c>), and mostly empty; <paramref name="about"/> is the player the text is about, or null.
    /// </summary>
    public delegate string? Says(string detail, Player? about);

    private static readonly Dictionary<string, Says> own = [];

    /// <summary>
    /// Adds a word that every plugin and the server's owner can write into their texts. Its name is the plugin's id, a dot,
    /// and a name; the description is for owners who look for words.
    /// </summary>
    public static void Add(string name, string description, Says says)
    {
        Server.RegisterWord(new WordSpec(name, description));
        if (own.Count == 0) Events.Word += (word, detail, about) => own.GetValueOrDefault(word)?.Invoke(detail, about);
        own[name] = says;
    }

    /// <summary>Fills in the words of a text: the game's, other plugins' and this one's own. Those nobody knows stay as they are.</summary>
    public static string FillIn(string text, Player? about = null)
    {
        var filled = new StringBuilder();
        int done = 0;
        for (int from = text.IndexOf('{'); from >= 0; from = text.IndexOf('{', from + 1))
        {
            int end = text.IndexOf('}', from), next = text.IndexOf('{', from + 1);
            if (end < 0) break;
            // (The last brace before the end is where a word may begin.)
            if (next >= 0 && next < end) continue;
            string inside = text[(from + 1)..end], otherwise = "", detail = "";
            if (inside.Split('|', 2) is [var before, var rest]) (inside, otherwise) = (before, rest);
            if (inside.Split(':', 2) is [var word, var more]) (inside, detail) = (word, more);
            // (The server cannot ask this plugin while it is asked by it.)
            if (!own.TryGetValue(inside, out var says)) continue;
            filled.Append(Others(text[done..from], about)).Append(says(detail, about) ?? otherwise);
            done = end + 1;
        }
        return filled.Append(Others(text[done..], about)).ToString();
    }

    /// <summary>
    /// A text whose letters go from one colour to the next, each a number such as <c>0xff8800</c>:
    /// <c>Words.Gradient("Welcome", 0xff0000, 0xffff00)</c>. (A single colour is a code: <c>"§#ff8800Hello"</c>. Bedrock players
    /// see the nearest of the colours they have.)
    /// </summary>
    public static string Gradient(string text, params int[] colours)
    {
        Rune[] letters = [.. text.EnumerateRunes()];
        if (colours.Length == 0) return text;
        double step = (colours.Length - 1) / (double)Math.Max(1, letters.Length - 1);
        var made = new StringBuilder();
        for (int i = 0; i < letters.Length; i++)
        {
            if (letters[i].Value != ' ')
            {
                int at = Math.Min((int)(i * step), colours.Length - 1), from = colours[at], to = colours[Math.Min(at + 1, colours.Length - 1)];
                int Mixed(int shift) => (int)Math.Floor((from >> shift & 255) + ((to >> shift & 255) - (from >> shift & 255)) * (i * step - at) + 0.5);
                made.Append($"§#{Mixed(16):x2}{Mixed(8):x2}{Mixed(0):x2}");
            }
            made.Append(letters[i].ToString());
        }
        return made.ToString();
    }

    private static string Others(string text, Player? about) => text.Contains('{') ? Server.FillIn(text, about?.Id) : text;
}
