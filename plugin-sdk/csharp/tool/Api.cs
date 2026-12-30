using System.Text.RegularExpressions;

namespace Flint.Tool;

/// <summary>
/// <c>string</c>, <c>bool</c>, <c>u8</c> and so on; <c>list</c> and <c>option</c> of one, <c>tuple</c> of several,
/// <c>result</c> of two (null for nothing), or <c>named</c>.
/// </summary>
sealed record WitType(string Kind, string Name, IReadOnlyList<WitType?> Of)
{
    public WitType(string kind) : this(kind, "", []) { }

    public static WitType Named(string name) => new("named", name, []);

    public WitType First => Of[0]!;

    public bool Is(string kind) => Kind == kind;

    /// <summary>The same for the same type, to know types by.</summary>
    public string Key => Kind + Name + (Of.Count == 0 ? "" : $"<{string.Join(",", Of.Select(t => t?.Key ?? "_"))}>");
}

/// <summary>A field of a record, a case of a variant or an enum, a flag, or what a function takes.</summary>
sealed record Member(string Name, IReadOnlyList<string> Doc, WitType? Type);

/// <summary>A record, variant, enum or flags.</summary>
sealed record Named(string Kind, string Name, IReadOnlyList<string> Doc, IReadOnlyList<Member> Members)
{
    public bool Is(string kind) => Kind == kind;
}

sealed record Function(string Name, IReadOnlyList<string> Doc, IReadOnlyList<Member> Params, WitType? Result)
{
    /// <summary>What it was called once, or null.</summary>
    public string? Was => Doc.FirstOrDefault(l => l.StartsWith("@was: "))?[6..];

    /// <summary>Whether it can fail, and gives nothing else back.</summary>
    public bool OnlyDone => Result is { Kind: "result" } r && r.Of[0] == null;

    /// <summary>Whether it is an event that nobody can call off, so that there is nothing to answer.</summary>
    public bool OnlyTold => Result is { Kind: "named", Name: "heard" };
}

/// <summary>
/// The plugin API as <c>flint.wit</c> describes it: its types, functions and events with their comments.
/// Only what that file uses of the WIT language is known here.
/// </summary>
sealed partial class Api
{
    public string Version { get; private set; } = "";
    public List<Named> Types { get; } = [];
    /// <summary>What a plugin can ask the server for.</summary>
    public List<Function> Functions { get; } = [];
    public List<Function> Events { get; } = [];

    /// <summary>
    /// All that the server calls, in the order of the numbers it is known by between the plugin's file and
    /// <c>Flint.Entry</c>: first what the file is asked for itself, then the events.
    /// </summary>
    public IEnumerable<Function> Called => Own.Concat(Events);

    public static readonly IReadOnlyList<Function> Own =
    [
        new("info", [], [], WitType.Named("plugin-info")),
        new("content", [], [], WitType.Named("content")),
        new("enable", [], [], new("result", "", [null, new WitType("string")])),
        new("disable", [], [], null),
    ];

    private readonly Dictionary<string, Named> byName = [];

    public Named Of(WitType t) => byName.TryGetValue(t.Name, out var named) ? named : throw new WrongException($"flint.wit: there is no type {t.Name}");

    public bool Is(WitType? t, string kind) => t is { Kind: "named" } && Of(t).Is(kind);

    public static Api Read(string text) => new Reader(text).All();

    private sealed partial class Reader
    {
        [GeneratedRegex(@"//([^\n]*)|->|%?[A-Za-z_][\w-]*|\d[\w.]*|\S")]
        private static partial Regex Tokens();

        [GeneratedRegex(@"^([us](8|16|32|64)|f32|f64|bool|char|string)$")]
        private static partial Regex Simple();

        private readonly List<(string Text, int Line)> tokens = [];
        private int at;
        private List<string> doc = [];
        /// <summary>Types that an interface calls something else (<c>use types.{name-tag as player-name-tag}</c>).</summary>
        private readonly Dictionary<string, string> others = [];
        private readonly Api api = new();

        public Reader(string text)
        {
            int line = 1, seen = 0;
            foreach (Match m in Tokens().Matches(text))
            {
                for (; seen < m.Index; seen++)
                {
                    if (text[seen] == '\n') line++;
                }
                tokens.Add((m.Value, line));
            }
        }

        /// <summary>The next token that is no comment. The <c>///</c> lines before it are kept in <see cref="doc"/>.</summary>
        private string Peek()
        {
            for (; at < tokens.Count; at++)
            {
                string token = tokens[at].Text;
                if (!token.StartsWith("//")) return token;
                if (token.StartsWith("///")) doc.Add(token[3..].Trim());
                else doc.Clear();
            }
            return "";
        }

        private string Next()
        {
            string token = Peek();
            at++;
            return token;
        }

        private List<string> Doc()
        {
            var taken = doc;
            doc = [];
            return taken;
        }

        private WrongException Wrong(string wanted)
        {
            var (text, line) = tokens[Math.Min(at, tokens.Count) - 1];
            return new($"flint.wit, line {line}: {wanted} expected, not \"{text}\"");
        }

        private void Expect(string what)
        {
            if (Next() != what) throw Wrong($"\"{what}\"");
        }

        private bool Given(string what)
        {
            if (Peek() != what) return false;
            at++;
            return true;
        }

        private string Name() => Next().TrimStart('%');

        private WitType? Type()
        {
            string word = Name();
            if (word == "_") return null;
            if (!Given("<")) return Simple().IsMatch(word) ? new WitType(word) : WitType.Named(others.GetValueOrDefault(word, word));
            List<WitType?> of = [];
            while (!Given(">"))
            {
                of.Add(Type());
                Given(",");
            }
            while (word == "result" && of.Count < 2) of.Add(null);
            return new WitType(word, "", of);
        }

        private Function Signature(string name, List<string> doc)
        {
            Expect("(");
            List<Member> taken = [];
            while (!Given(")"))
            {
                string param = Name();
                Expect(":");
                taken.Add(new Member(param, [], Type()));
                Given(",");
            }
            return new Function(name, doc, taken, Given("->") ? Type() : null);
        }

        /// <summary>What stands between { and }, one after another.</summary>
        private List<Member> Members(string kind)
        {
            List<Member> all = [];
            Expect("{");
            while (Peek() != "}")
            {
                var doc = Doc();
                string name = Name();
                WitType? type = null;
                if (kind == "record")
                {
                    Expect(":");
                    type = Type();
                }
                else if (Given("("))
                {
                    type = Type();
                    Expect(")");
                }
                all.Add(new Member(name, doc, type));
                Given(",");
            }
            Expect("}");
            return all;
        }

        private void Inside(List<Function> functions)
        {
            Expect("{");
            while (Peek() != "}")
            {
                var doc = Doc();
                string word = Name();
                switch (word)
                {
                    // (Every type is known by its name everywhere.)
                    case "use":
                        string last = "";
                        for (string name = Next(); name != ";"; name = Next())
                        {
                            if (name == "as") others[Peek()] = last;
                            last = name;
                        }
                        break;
                    case "record" or "variant" or "enum" or "flags":
                        var named = new Named(word, Name(), doc, Members(word));
                        api.byName.Add(named.Name, named);
                        api.Types.Add(named);
                        break;
                    default:
                        Expect(":");
                        Expect("func");
                        functions.Add(Signature(word, doc));
                        Expect(";");
                        break;
                }
            }
            Expect("}");
        }

        public Api All()
        {
            Expect("package");
            string name = "";
            for (string word = Next(); word != ";"; word = Next()) name += word;
            api.Version = name[(name.IndexOf('@') + 1)..];
            while (Peek() != "")
            {
                string word = Next(), called = Name();
                if (word == "world") break;
                if (word != "interface") throw Wrong("an interface or a world");
                Doc();
                others.Clear();
                Inside(called == "events" ? api.Events : api.Functions);
            }
            return api;
        }
    }
}

/// <summary>Something the author of the plugin is told in one line.</summary>
sealed class WrongException(string message) : Exception(message);
