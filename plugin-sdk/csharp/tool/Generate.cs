using System.Globalization;
using System.Security;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Flint.Tool;

/// <summary>
/// Makes the C# classes of the plugin API from <c>flint.wit</c>: a type for each of its types, <c>Server</c> with all a plugin can
/// ask for, <c>Events</c> with all it is told, and what brings both across.
/// </summary>
sealed partial class Generate
{
    /// <summary>The numbers of players and other entities: these are <c>EntityId</c>, which players and entities are as well.</summary>
    private static readonly HashSet<string> Entities =
        ["attacker", "entity", "id", "ignore", "only", "owner", "player", "shooter", "target", "vehicle", "viewer", "who"];
    /// <summary>These the SDK has in its own way: <c>ServerException</c>, and what returns nothing.</summary>
    private static readonly HashSet<string> OwnWay = ["error", "heard"];
    /// <summary>More numbers than these are handed over in memory.</summary>
    public const int Most = 16;
    /// <summary>A constructor with more than these nobody can read.</summary>
    private const int Readable = 7;

    private readonly Api api;
    private readonly JsonElement defaults;
    private readonly Names names;
    private readonly Abi abi;

    private Generate(Api api, JsonElement defaults)
    {
        this.api = api;
        this.defaults = defaults;
        names = new Names(api);
        abi = new Abi(api, names);
    }

    /// <summary>The files, by their names.</summary>
    public static Dictionary<string, string> All(Api api, string defaults)
    {
        using var read = JsonDocument.Parse(defaults);
        var g = new Generate(api, read.RootElement);
        Dictionary<string, string> files = new()
        {
            ["Types.cs"] = string.Join("\n", api.Types.Where(t => !OwnWay.Contains(t.Name)).Select(g.Type)),
            ["Server.cs"] = g.Server(),
            ["Events.cs"] = g.Events(),
            ["Entry.cs"] = g.Entry(),
        };
        // (Last: by now it is known what is needed.)
        files["Codec.cs"] = "/// <summary>Brings values into the memory shared with the server and back.</summary>\ninternal static unsafe class Codec\n{\n" + g.abi.Methods().TrimEnd() + "\n}\n";
        files["layout.txt"] = string.Concat(api.Types.Select(t => g.abi.Layout(WitType.Named(t.Name)) + "\n"));
        foreach (string name in files.Keys.Where(n => n.EndsWith(".cs")).ToList())
        {
            files[name] = "// Made from flint.wit when the SDK is built: do not change it here.\n#nullable enable\nusing System.Diagnostics.CodeAnalysis;\n\nnamespace Flint;\n\n" + files[name];
        }
        return files;
    }

    // ----- comments -----

    [GeneratedRegex("`([^`]*)`")]
    private static partial Regex Quoted();

    /// <summary>The comment of something in <c>flint.wit</c> as C# has it.</summary>
    private static string Doc(IReadOnlyList<string> lines, string indent)
    {
        string all = string.Join("\n", lines.Where(l => !l.StartsWith("@older:") && !l.StartsWith("@was:") && !l.StartsWith("-----"))).Trim('\n');
        if (all.Length == 0) return "";
        all = Quoted().Replace(SecurityElement.Escape(all)!.Replace("&apos;", "'").Replace("&quot;", "\""), "<c>$1</c>");
        string[] parts = all.Split("\n\n", StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length > 1) all = string.Join("\n", parts.Select(p => $"<para>\n{p}\n</para>"));
        else if (!all.Contains('\n')) return $"{indent}/// <summary>{all}</summary>\n";
        return string.Concat($"<summary>\n{all}\n</summary>".Split('\n').Select(l => $"{indent}/// {l}\n"));
    }

    // ----- the types -----

    private string Type(Named named)
    {
        string name = Names.Pascal(named.Name);
        StringBuilder made = new(Doc(named.Doc, ""));
        switch (named.Kind)
        {
            case "enum" or "flags":
                bool flags = named.Is("flags");
                made.Append(flags ? $"[Flags]\npublic enum {name}{(named.Members.Count > 31 ? " : uint" : "")}\n{{\n" : $"public enum {name}\n{{\n");
                for (int i = 0; i < named.Members.Count; i++)
                {
                    made.Append(Doc(named.Members[i].Doc, "    ")).Append($"    {Names.Pascal(named.Members[i].Name)} = {(flags ? 1u << i : i)},\n");
                }
                break;
            case "variant":
                Variant(named, name, made);
                break;
            default:
                Record(named, name, made);
                break;
        }
        return made.Append("}\n").ToString();
    }

    private void Variant(Named named, string name, StringBuilder made)
    {
        made.Append($"public abstract partial record {name}\n{{\n    private {name}() {{ }}\n\n    /// <summary>Which of the cases it is, as the server counts them.</summary>\n    internal abstract int Tag {{ get; }}\n\n");
        if (named.Members.Any(m => m.Type == null)) made.Append($"    private sealed record Bare(int Case, string Called) : {name}\n    {{\n        internal override int Tag => Case;\n\n        public override string ToString() => Called;\n    }}\n\n");
        for (int i = 0; i < named.Members.Count; i++)
        {
            var m = named.Members[i];
            string own = Names.Part(named.Name, m.Name);
            made.Append(Doc(m.Doc, "    "));
            if (m.Type == null)
            {
                made.Append($"    public static readonly {name} {own} = new Bare({i}, \"{own}\");\n\n");
                continue;
            }
            string type = names.Type(m.Type);
            made.Append($"    public sealed record {own}({type} Value) : {name}\n    {{\n        internal override int Tag => {i};\n    }}\n\n");
            // What says by itself which case it is: `Behaviour = new FoodSpec(2, 0.4f)`. (C# has no such thing for interfaces.)
            if (named.Members.Count(o => o.Type?.Key == m.Type.Key) == 1 && !type.StartsWith("IReadOnlyList")) made.Append($"    public static implicit operator {name}({type} value) => new {own}(value);\n\n");
        }
        made.Length--;
    }

    /// <summary>What a field is when it is left out, as C# writes it; null if it has to be given.</summary>
    private string? Left(Named record, Member field)
    {
        var t = field.Type!;
        if (defaults.TryGetProperty(record.Name, out var own) && own.TryGetProperty(field.Name, out var value)) return Said(t, value);
        if (t.Is("option")) return "null";
        // (A picture, a file, pixels: nothing that is empty unless one says so.)
        if (t.Is("list")) return Numbers(t.First.Kind) ? null : "[]";
        if (t.Is("bool")) return "false";
        if (api.Is(t, "flags")) return "0";
        // A field that came later says what it is to plugins from before it.
        foreach (string line in field.Doc)
        {
            int at = line.IndexOf("@older: ");
            string older = at < 0 ? "" : line[(at + 8)..];
            if (at < 0 || older.Contains(' ')) continue;
            using var said = JsonDocument.Parse(double.TryParse(older, CultureInfo.InvariantCulture, out _) ? older : JsonSerializer.Serialize(older));
            return Said(t, said.RootElement);
        }
        return null;
    }

    /// <summary>A value of <c>defaults.json</c> as C# writes it.</summary>
    private string Said(WitType t, JsonElement value)
    {
        if (value.ValueKind == JsonValueKind.Null) return "null";
        if (t.Is("option")) return Said(t.First, value);
        switch (t.Kind)
        {
            case "bool":
                return value.GetBoolean() ? "true" : "false";
            case "f32":
                return value.GetRawText() + "f";
            case "string":
                return JsonSerializer.Serialize(value.GetString());
            case "list":
                return $"[{string.Join(", ", value.EnumerateArray().Select(v => Said(t.First, v)))}]";
            case "tuple":
                return $"({string.Join(", ", value.EnumerateArray().Select((v, i) => Said(t.Of[i]!, v)))})";
            case "named":
                string name = names.Type(t);
                if (value.ValueKind == JsonValueKind.Array) return value.GetArrayLength() == 0 ? "0" : Flags(t, value);
                if (value.ValueKind == JsonValueKind.String) return $"{name}.{Names.Part(t.Name, value.GetString()!)}";
                return $"new() {{ {string.Join(", ", value.EnumerateObject().Select(p => $"{Names.Part(t.Name, p.Name)} = {Said(api.Of(t).Members.First(m => m.Name == p.Name).Type!, p.Value)}"))} }}";
            default:
                return value.GetRawText();
        }
    }

    private bool SameAs(Named record, Member field, out string other)
    {
        other = "";
        if (!defaults.TryGetProperty(record.Name, out var own) || !own.TryGetProperty(field.Name, out var value)) return false;
        if (value.ValueKind != JsonValueKind.Object || !value.TryGetProperty("same-as", out var same)) return false;
        other = Names.Part(record.Name, same.GetString()!);
        return true;
    }

    private void Record(Named named, string name, StringBuilder made)
    {
        made.Append($"public sealed partial record {name}\n{{\n");
        List<(string Type, string Own, string Taken)> needed = [];
        foreach (var m in named.Members)
        {
            string type = names.Type(m.Type), own = Names.Part(named.Name, m.Name);
            made.Append(Doc(m.Doc, "    "));
            if (SameAs(named, m, out string other))
            {
                string kept = Names.Camel(m.Name) + "_";
                made.Append($"    public {type} {own}\n    {{\n        get => {kept} ?? {other};\n        init => {kept} = value;\n    }}\n\n    private readonly {type}? {kept};\n\n");
                continue;
            }
            string? left = Left(named, m);
            if (left == null) needed.Add((type, own, Names.Camel(m.Name)));
            // (What C# starts with anyway is left out. The blocks of an area change under way.)
            string start = left is null or "null" or "false" or "0" or "0f" ? "" : $" = {left};";
            made.Append($"    public {(left == null ? "required " : "")}{type} {own} {{ get; {(named.Name == "block-area" ? "set" : "init")}; }}{start}\n\n");
        }
        if (needed.Count is > 0 and <= Readable)
        {
            made.Append($"    public {name}() {{ }}\n\n    /// <summary>With what every one needs. The rest is added with <c>{{ ... }}</c>.</summary>\n    [SetsRequiredMembers]\n");
            made.Append($"    public {name}({string.Join(", ", needed.Select(n => $"{n.Type} {n.Taken}"))})\n    {{\n");
            foreach (var (_, own, taken) in needed) made.Append($"        {own} = {taken};\n");
            made.Append("    }\n\n");
        }
        if (named.Name is "player" or "entity")
        {
            Methods(named, made);
            // (However they were when each of the two was made: `playing.Contains(player)`.)
            made.Append($"    /// <summary>Whether it is the same {named.Name}, however they were when each was made.</summary>\n    public bool Equals({name}? other) => other is not null && other.Uuid == Uuid;\n\n");
            made.Append("    public override int GetHashCode() => Uuid.GetHashCode();\n\n");
        }
        made.Length--;
    }

    // ----- what a plugin can ask for -----

    private static bool IsEntity(Member p) => (p.Type!.Is("option") ? p.Type.First : p.Type).Is("s32") && (Entities.Contains(p.Name) || p.Name == "by" && p.Type.Is("option"));

    /// <summary>Whether it is those that something is for, however many, and nobody named is everybody.</summary>
    private static bool AreEntities(Member p) => p.Name == "only" && p.Type!.Is("option") && p.Type.First.Is("list") && p.Type.First.First.Is("s32");

    /// <summary>What becomes of a call that was for a player or an entity that is not there: nothing, if <c>defaults.json</c> says so.</summary>
    private bool GoneIsNothing(Function f) => defaults.GetProperty("gone-is-nothing").GetProperty("calls").EnumerateArray().Any(c => c.GetString() == f.Name);

    /// <summary>What a value of a call is when it is left out at its end, if <c>defaults.json</c> says it.</summary>
    private string? Usual(Function f, Member p) =>
        defaults.TryGetProperty("calls", out var calls) && calls.TryGetProperty(f.Name, out var own) && own.TryGetProperty(p.Name, out var value) ? api.Is(p.Type!, "flags") ? Flags(p.Type!, value) : Said(p.Type!, value) : null;

    private string Flags(WitType t, JsonElement value) => string.Join(" | ", value.EnumerateArray().Select(v => $"{names.Type(t)}.{Names.Part(t.Name, v.GetString()!)}"));

    /// <summary>How many of the first values of a call have to be given.</summary>
    private int Needed(Function f)
    {
        int needed = f.Params.Count;
        while (needed > 0 && (CanGo(f.Params[needed - 1]) || Usual(f, f.Params[needed - 1]) != null)) needed--;
        return needed;
    }

    private static bool CanGo(Member p) => p.Type!.Is("option") || p.Type.Is("bool") || p.Type.Is("list") && !Numbers(p.Type.First.Kind);

    private static bool Numbers(string kind) => Names.Arrays.ContainsKey(kind) || kind is "f32" or "f64";

    /// <summary>What a function takes, as C# writes it. What may be missing at the end may be left out.</summary>
    private List<string> Taken(Function f, int skip = 0, bool everybody = false)
    {
        int needed = Needed(f);
        List<string> taken = [];
        for (int i = skip; i < f.Params.Count; i++)
        {
            var p = f.Params[i];
            if (AreEntities(p))
            {
                if (!everybody) taken.Add($"params IReadOnlyList<EntityId>? {Names.Camel(p.Name)}");
                continue;
            }
            string type = IsEntity(p) ? "EntityId" + (p.Type!.Is("option") ? "?" : "") : names.Type(p.Type);
            bool leaves = i >= needed, empty = leaves && IsMade(p);
            string left = p.Type!.Is("bool") ? "false" : empty || p.Type.Is("option") ? "null" : Usual(f, p)!;
            taken.Add($"{type}{(empty ? "?" : "")} {Names.Camel(p.Name)}{(leaves ? $" = {left}" : "")}");
        }
        return taken;
    }

    /// <summary>Whether it is made anew when it is left out: C# has only plain values there.</summary>
    private bool IsMade(Member p) => p.Type!.Is("list") || api.Is(p.Type, "record");

    private static WitType? Result(Function f) => f.Result is { Kind: "result" } r ? r.Of[0] : f.Result;

    private string Returned(Function f) => f.OnlyDone ? "bool" : Result(f) is { } r ? names.Type(r) + (GoneIsNothing(f) && !r.Is("bool") ? "?" : "") : "void";

    /// <summary>What the server can do with a player or an entity, as methods of it.</summary>
    private void Methods(Named named, StringBuilder made)
    {
        string[] firsts = named.Name == "player" ? ["player", "entity", "id"] : ["entity", "id"];
        foreach (var f in api.Functions)
        {
            if (f.Params.Count == 0 || !f.Params[0].Type!.Is("s32") || !firsts.Contains(f.Params[0].Name)) continue;
            // (A job, a timer or a line has a number that is called `id`, too.)
            if (f.Params[0].Name == "id" && !f.Name.Contains("entity")) continue;
            string name = Names.Pascal(f.Name);
            if (named.Members.Any(m => Names.Part(named.Name, m.Name) == name)) continue;
            string given = string.Concat(f.Params.Skip(1).Select(p => ", " + Names.Camel(p.Name))), taken = string.Join(", ", Taken(f, 1));
            made.Append(Doc(f.Doc, "    ")).Append($"    public {Returned(f)} {name}({taken}) => Server.{name}(this{given});\n\n");
            if (f.Was != null) made.Append($"    [Obsolete(\"It is called {name} now.\")]\n    public {Returned(f)} {Names.Pascal(f.Was)}({taken}) => Server.{name}(this{given});\n\n");
        }
    }

    private string Server()
    {
        StringBuilder made = new("/// <summary>Everything a plugin can ask the server for. What cannot be done throws a <see cref=\"ServerException\"/> that says why.</summary>\npublic static unsafe partial class Server\n{\n");
        // (The plugin's file asks the server for the functions that are still in here when what nobody calls was taken out: `Fit`.)
        for (int i = 0; i < api.Functions.Count; i++)
        {
            var f = api.Functions[i];
            made.Append(Doc(f.Doc, "    ")).Append($"    public static {Returned(f)} {Names.Pascal(f.Name)}({string.Join(", ", Taken(f))})\n    {{\n");
            Call(f, i, made);
            made.Append("    }\n\n");
            string name = Names.Pascal(f.Name);
            if (f.Was != null) made.Append($"    [Obsolete(\"It is called {name} now.\")]\n    public static {Returned(f)} {Names.Pascal(f.Was)}({string.Join(", ", Taken(f))}) => {name}({string.Join(", ", f.Params.Select(p => Names.Camel(p.Name)))});\n\n");
            // (Nobody named is everybody, but a list of nobody is nobody.)
            if (f.Params.Any(AreEntities)) made.Append(Doc(f.Doc, "    ")).Append($"    public static {Returned(f)} {name}({string.Join(", ", Taken(f, 0, true))}) => {name}({string.Join(", ", f.Params.Select(p => AreEntities(p) ? "(IReadOnlyList<EntityId>?)null" : Names.Camel(p.Name)))});\n\n");
        }
        made.Length--;
        return made.Append("}\n").ToString();
    }

    private void Call(Function f, int number, StringBuilder made)
    {
        WitType[] types = [.. f.Params.Select(p => p.Type!)];
        string flat = abi.Flat(types), back = f.Result == null ? "" : abi.Flat(f.Result);
        // (The leaving out of a list is an empty one.)
        int needed = Needed(f);
        string[] values = [.. f.Params.Select((p, i) => AreEntities(p) ? $"Host.Numbers({Names.Camel(p.Name)})" : IsEntity(p) ? Names.Camel(p.Name) + (p.Type!.Is("option") ? "?.Value" : ".Value") : Names.Camel(p.Name) + (i >= needed && IsMade(p) ? p.Type!.Is("list") ? " ?? []" : $" ?? {Usual(f, p)}" : ""))];
        bool room = types.Any(abi.Apart) || flat.Length > Most || back.Length > 1;
        made.Append($"        long* n = stackalloc long[{Math.Max(1, Math.Min(flat.Length, Most) + (back.Length > 1 ? 1 : 0))}];\n");
        if (room) made.Append("        var mark_ = Room.Mark();\n");
        if (flat.Length > Most)
        {
            var all = new WitType("tuple", "", types);
            var places = abi.Places(types);
            made.Append($"        byte* given_ = Room.Take({abi.Size(all)}, {abi.Align(all)});\n");
            for (int i = 0; i < types.Length; i++) made.Append("        ").Append(abi.Store(types[i], places[i] == 0 ? "given_" : $"given_ + {places[i]}", values[i])).Append('\n');
            made.Append("        n[0] = (uint)given_;\n");
            flat = "i";
        }
        else
        {
            int at = 0;
            for (int i = 0; i < types.Length; i++)
            {
                made.Append("        ").Append(abi.Lower(types[i], at == 0 ? "n" : $"n + {at}", values[i])).Append('\n');
                at += abi.Flat(types[i]).Length;
            }
        }
        if (back.Length > 1) made.Append($"        byte* back_ = Room.Take({abi.Size(f.Result!)}, {abi.Align(f.Result!)});\n        n[{flat.Length}] = (uint)back_;\n");
        made.Append($"        Host.Call({number}, n);\n");
        if (room) made.Append("        Room.Back(mark_);\n");
        if (f.Result is not { } result) return;
        var said = Result(f);
        if (result.Is("result"))
        {
            int inside = Math.Max(said == null ? 1 : abi.Align(said), 4);
            string error = $"(back_ + {inside})";
            if (said == null)
            {
                made.Append($"        return *back_ == 0 || Host.Gone{error};\n");
                return;
            }
            if (!GoneIsNothing(f)) made.Append($"        if (*back_ != 0) throw Host.Refused{error};\n");
            else made.Append($"        if (*back_ != 0) return Host.Gone{error}{(said.Is("bool") ? "" : " ? null : null")};\n");
            made.Append($"        {(abi.Apart(said) ? "var result_ =" : "return")} {abi.Load(said, $"back_ + {inside}")};\n");
        }
        else
        {
            made.Append($"        {(abi.Apart(result) ? "var result_ =" : "return")} {(back.Length > 1 ? abi.Load(result, "back_") : abi.Lift(result, "n"))};\n");
        }
        if (abi.Apart(said)) made.Append("        Host.Release();\n        return result_;\n");
    }

    // ----- what a plugin is told -----

    /// <summary>The answer that lets an event go on as if the plugin were not there, and has the next one told as well.</summary>
    private string Allowed(WitType t)
    {
        foreach (string word in (string[])["allow", "pass"])
        {
            if (api.Of(t).Members.Any(m => m.Name == word && m.Type == null)) return $"{names.Type(t)}.{Names.Part(t.Name, word)}";
        }
        return $"{names.Type(t)}.Unhandled";
    }

    private string Events()
    {
        StringBuilder made = new("/// <summary>All that a plugin can be told of. It is told of what it listens to: <c>Events.Join += player => ...</c>. Who returns nothing lets things go on.</summary>\npublic static unsafe partial class Events\n{\n");
        int which = Api.Own.Count;
        foreach (var e in api.Events)
        {
            string own = e.Name.StartsWith("on-") ? e.Name[3..] : e.Name, name = Names.Pascal(own), kept = Names.Camel(own) + "_", handler = name + "Handler";
            string taken = string.Join(", ", e.Params.Select(p => $"{names.Type(p.Type)} {Names.Camel(p.Name)}"));
            string result = e.OnlyTold ? "void" : names.Type(e.Result);
            // (Who only wants to know says nothing. Work for somebody else has to come to something.)
            bool may = !e.OnlyTold && !MustAnswer(e.Result!), must = !e.OnlyTold && !may;
            made.Append($"    /// <summary>Hears of <see cref=\"{name}\"/>.</summary>\n    public delegate {(must ? result : "void")} {handler}({taken});\n\n");
            string kind = must || !may ? $"Event<{handler}>" : $"Event<{handler}, {name}Answer>";
            if (may) made.Append($"    /// <summary>Has a say in <see cref=\"{name}\"/>.</summary>\n    public delegate {result} {name}Answer({taken});\n\n");
            made.Append($"    private static {kind}? {kept};\n\n").Append(Doc(e.Doc, "    "));
            made.Append($"    public static {kind} {name}\n    {{\n        get => {kept} ??= new({which}, \"{e.Name}\", {name}Called);\n        set {{ }}\n    }}\n\n");
            Called(e, name, kept, handler, result, made);
            which++;
        }
        made.Length--;
        return made.Append("}\n").ToString();
    }

    private static bool MustAnswer(WitType t) => t.Is("option") || t.Name is "job-end" or "chunk-outcome";

    /// <summary>What brings an event to those who listen, and their answer back.</summary>
    private void Called(Function e, string name, string kept, string handler, string result, StringBuilder made)
    {
        made.Append($"    private static void {name}Called(long* n)\n    {{\n");
        WitType[] types = [.. e.Params.Select(p => p.Type!)];
        bool inMemory = abi.Flat(types).Length > Most;
        var places = abi.Places(types);
        int at = 0;
        if (inMemory) made.Append("        byte* given_ = (byte*)n[0];\n");
        for (int i = 0; i < types.Length; i++)
        {
            string value = inMemory ? abi.Load(types[i], places[i] == 0 ? "given_" : $"given_ + {places[i]}") : abi.Lift(types[i], at == 0 ? "n" : $"n + {at}");
            made.Append($"        var {Names.Camel(e.Params[i].Name)} = {value};\n");
            at += abi.Flat(types[i]).Length;
        }
        if (types.Any(abi.Apart)) made.Append("        Host.Release();\n");
        string given = string.Join(", ", e.Params.Select(p => Names.Camel(p.Name)));
        string each = $"        foreach (var one_ in {kept}!.All)\n        {{\n            try\n            {{\n";
        if (e.OnlyTold)
        {
            made.Append(each).Append($"                (({handler})one_)({given});\n            }}\n            catch (Exception wrong_)\n            {{\n                Entry.Failed(\"{name}\", wrong_);\n            }}\n        }}\n        n[0] = 1;\n    }}\n\n");
            return;
        }
        var r = e.Result!;
        bool maybe = r.Is("option");
        string unhandled = maybe ? "null" : result + ".Unhandled", allowed = maybe ? "null" : Allowed(r);
        if (!maybe && (api.Of(r).Members[0] is not { Name: "unhandled", Type: null })) throw new WrongException($"flint.wit: the first of {r.Name} is not `unhandled`");
        // The first who has something to say about it is heard.
        made.Append($"        {result} answer_ = {unhandled};\n").Append(each);
        if (maybe)
        {
            made.Append($"                answer_ = (({handler})one_)({given});\n                if (answer_ != null) break;\n            }}\n            catch (Exception wrong_)\n            {{\n");
            made.Append($"                Entry.Failed(\"{name}\", wrong_);\n            }}\n        }}\n");
        }
        else
        {
            if (MustAnswer(r)) made.Append($"                var said_ = (({handler})one_)({given});\n");
            else made.Append($"                var said_ = {allowed};\n                if (one_ is {handler} hears_) hears_({given});\n                else said_ = (({name}Answer)one_)({given});\n");
            made.Append($"                if (said_ != {unhandled}) answer_ = said_;\n                if (said_ != {unhandled} && said_ != {allowed}) break;\n            }}\n            catch (Exception wrong_)\n            {{\n");
            // (Work for somebody else says to them what went wrong.)
            bool work = r.Name is "job-end" or "chunk-outcome";
            if (!work) made.Append($"                Entry.Failed(\"{name}\", wrong_);\n");
            made.Append($"                answer_ = {(work ? $"new {result}.Failed(Entry.Told(wrong_))" : allowed)};\n            }}\n        }}\n");
        }
        Back(r, "answer_", made);
        made.Append("    }\n\n");
    }

    private void Back(WitType t, string value, StringBuilder made)
    {
        if (abi.Flat(t).Length == 1) made.Append($"        {abi.Lower(t, "n", value)}\n");
        else made.Append($"        byte* back_ = Room.Take({abi.Size(t)}, {abi.Align(t)});\n        {abi.Store(t, "back_", value)}\n        n[0] = (uint)back_;\n");
    }

    /// <summary>What <c>Entry</c> has to know of the API: how what the plugin's file is asked for itself is answered, and what nobody hears.</summary>
    private string Entry()
    {
        StringBuilder made = new("public static unsafe partial class Entry\n{\n");
        // (Zeros are "unhandled", none and "nothing went wrong".)
        string kinds = string.Join(", ", api.Called.Select(f => f.Result != null && abi.Flat(f.Result).Length > 1 ? "true" : "false"));
        made.Append($"    /// <summary>Of all the server calls: whether the answer is where one is in memory.</summary>\n    private static ReadOnlySpan<bool> InMemory => [{kinds}];\n\n");
        foreach (string name in (string[])["plugin-info", "content"])
        {
            var t = WitType.Named(name);
            made.Append($"    private static void Answer(long* n, {names.Type(t)} answer)\n    {{\n");
            Back(t, "answer", made);
            made.Append("    }\n\n");
        }
        made.Length--;
        return made.Append("}\n").ToString();
    }
}
