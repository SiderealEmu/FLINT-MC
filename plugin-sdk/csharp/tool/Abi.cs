using System.Text;

namespace Flint.Tool;

/// <summary>
/// Writes the C# code that brings values from a plugin's objects into the memory it shares with the server and back: the
/// "canonical ABI" of WebAssembly components.
///
/// What a value is made of there is a list of plain numbers (<see cref="Flat(WitType)"/>), or bytes in memory
/// (<see cref="Size"/>). The numbers of a call lie in a row of <c>long</c>s, of which a smaller one takes the lower bytes: so
/// they are the same whatever kinds the cases of a variant share a place with. For each type that is needed a method is
/// written, once (<see cref="Methods"/>).
/// </summary>
sealed class Abi(Api api, Names names)
{
    private readonly HashSet<string> asked = [];
    private readonly Queue<Action> wanted = [];
    private readonly StringBuilder text = new();

    // ----- how values are laid out -----

    /// <summary>The payloads of what is one of several, null where there is none.</summary>
    private IReadOnlyList<WitType?> Cases(WitType t) => t.Kind switch
    {
        "option" => [null, t.First],
        "result" => t.Of,
        _ => [.. api.Of(t).Members.Select(m => m.Type)],
    };

    private bool OneOf(WitType t) => t.Is("option") || t.Is("result") || api.Is(t, "variant");

    private IReadOnlyList<WitType> Parts(WitType t) => [.. (t.Is("tuple") ? t.Of : api.Of(t).Members.Select(m => m.Type)).Select(p => p!)];

    private static int Up(int n, int align) => (n + align - 1) / align * align;

    public int Align(WitType t) => t.Kind switch
    {
        "bool" or "u8" or "s8" => 1,
        "u16" or "s16" => 2,
        "u64" or "s64" or "f64" => 8,
        "u32" or "s32" or "f32" or "char" or "string" or "list" => 4,
        _ when api.Is(t, "enum") => 1,
        _ when api.Is(t, "flags") => Size(t),
        _ => (OneOf(t) ? Cases(t) : Parts(t)).Where(p => p != null).Select(p => Align(p!)).DefaultIfEmpty(1).Max(),
    };

    public int Size(WitType t)
    {
        switch (t.Kind)
        {
            case "string" or "list":
                return 8;
            case "named" or "tuple" or "option" or "result":
                break;
            default:
                return Align(t);
        }
        if (api.Is(t, "enum")) return 1;
        if (api.Is(t, "flags"))
        {
            int n = api.Of(t).Members.Count;
            if (n > 32) throw new WrongException($"more than 32 flags in {t.Name}");
            return n <= 8 ? 1 : n <= 16 ? 2 : 4;
        }
        if (OneOf(t)) return Up(Payload(t) + Cases(t).Where(p => p != null).Select(p => Size(p!)).DefaultIfEmpty(0).Max(), Align(t));
        int at = 0;
        foreach (var p in Parts(t)) at = Up(at, Align(p)) + Size(p);
        return Up(at, Align(t));
    }

    /// <summary>Where in one of several what it holds begins.</summary>
    private int Payload(WitType t)
    {
        if (Cases(t).Count > 256) throw new WrongException($"more than 256 cases in {t.Name}");
        return Cases(t).Where(p => p != null).Select(p => Align(p!)).DefaultIfEmpty(1).Max();
    }

    public List<int> Places(IEnumerable<WitType> parts)
    {
        List<int> all = [];
        int at = 0;
        foreach (var p in parts)
        {
            at = Up(at, Align(p));
            all.Add(at);
            at += Size(p);
        }
        return all;
    }

    /// <summary>The numbers a value is made of when it is handed over without memory: <c>i</c>, <c>l</c>, <c>f</c> or <c>d</c> each.</summary>
    public string Flat(WitType t)
    {
        switch (t.Kind)
        {
            case "u64" or "s64":
                return "l";
            case "f32":
                return "f";
            case "f64":
                return "d";
            case "string" or "list":
                return "ii";
            case "named" or "tuple" or "option" or "result":
                break;
            default:
                return "i";
        }
        if (api.Is(t, "enum") || api.Is(t, "flags")) return "i";
        if (!OneOf(t)) return Flat(Parts(t));
        StringBuilder of = new("i");
        foreach (var p in Cases(t))
        {
            string own = p == null ? "" : Flat(p);
            for (int i = 0; i < own.Length; i++)
            {
                if (i + 1 == of.Length) of.Append(own[i]);
                else if (of[i + 1] != own[i]) of[i + 1] = (of[i + 1], own[i]) is ('i', 'f') or ('f', 'i') ? 'i' : 'l';
            }
        }
        return of.ToString();
    }

    public string Flat(IEnumerable<WitType> types) => string.Concat(types.Select(Flat));

    /// <summary>
    /// How a type lies in memory, for Flint's own check (<c>src/plugin/modules.rs</c>): size, alignment, where its parts are and
    /// its numbers.
    /// </summary>
    public string Layout(WitType t)
    {
        IEnumerable<int> parts = OneOf(t) ? [Payload(t)] : api.Is(t, "enum") || api.Is(t, "flags") ? [] : Places(Parts(t));
        return $"{t.Name} {Size(t)} {Align(t)} [{string.Join(",", parts)}] {Flat(t)}";
    }

    /// <summary>Whether something of it lies in memory of its own, for which the server asks.</summary>
    public bool Apart(WitType? t) => t != null && (t.Is("string") || t.Is("list") || t.Of.Any(Apart) || t.Is("named") && api.Of(t).Members.Any(m => Apart(m.Type)));

    // ----- the methods -----

    /// <summary>The name of a type in the names of methods.</summary>
    private static string Called(WitType? t) =>
        t == null ? "Nothing" : (t.Is("named") ? Names.Pascal(t.Name) : Names.Pascal(t.Kind)) + string.Concat(t.Of.Select(Called));

    /// <summary>The name of a method, which is written if it is not there yet.</summary>
    private string Method(string doing, WitType t, Action write)
    {
        string name = doing + Called(t);
        if (asked.Add(name)) wanted.Enqueue(write);
        return "Codec." + name;
    }

    /// <summary>All the methods that were asked for.</summary>
    public string Methods()
    {
        while (wanted.TryDequeue(out var write)) write();
        return text.ToString();
    }

    private void Line(string line) => text.Append(line).Append('\n');

    private static bool Numbers(WitType t) => t.Is("list") && Names.Arrays.ContainsKey(t.First.Kind);

    private static string Plus(string at, int n) => n == 0 ? at : $"{at} + {n}";

    private static string Slot(string at, int n) => $"n[{(at == "n" ? n : int.Parse(at[4..]) + n)}]";

    /// <summary>What a value of the type is as it is told by the bits of a number.</summary>
    private string FromBits(WitType t, string number) => t.Kind switch
    {
        "bool" => $"(int){number} != 0",
        "char" => $"(char){number}",
        "u64" or "s64" => number,
        "f32" => $"BitConverter.Int32BitsToSingle((int){number})",
        "f64" => $"BitConverter.Int64BitsToDouble({number})",
        "named" => $"({names.Type(t)}){number}",
        _ => $"(int){number}",
    };

    private bool Plain(WitType t) => t.Of.Count == 0 && t.Kind is not ("named" or "string") || api.Is(t, "enum") || api.Is(t, "flags");

    /// <summary>An expression for the value of this type at an address.</summary>
    public string Load(WitType t, string at)
    {
        if (Plain(t))
        {
            string pointer = (t.Kind == "named" ? Size(t) switch { 1 => "u8", 2 => "u16", _ => "s32" } : t.Kind) switch
            {
                "bool" or "u8" => "byte*",
                "s8" => "sbyte*",
                "u16" => "ushort*",
                "s16" => "short*",
                "u64" or "s64" => "long*",
                "f32" => "float*",
                "f64" => "double*",
                _ => "int*",
            };
            string held = $"*({pointer})({at})";
            return t.Kind switch { "bool" => held + " != 0", "char" => "(char)" + held, "named" => $"({names.Type(t)})({held})", _ => held };
        }
        string room = $"*(byte**)({at}), *(int*)({Plus(at, 4)})";
        if (t.Is("string")) return $"Host.Text({room})";
        if (Numbers(t)) return $"Room.Numbers<{Names.Arrays[t.First.Kind]}>({room})";
        if (t.Is("list")) return $"{LoadList(t)}({room})";
        return Method("Load", t, () => WriteLoad(t)) + $"({at})";
    }

    private string LoadList(WitType t) => Method("Load", t, () =>
    {
        var of = t.First;
        Line($"    internal static {names.Type(t)} Load{Called(t)}(byte* at, int length)");
        Line("    {");
        Line($"        var all = new {names.Type(of)}[length];");
        Line($"        for (int i = 0; i < length; i++) all[i] = {Load(of, $"at + i * {Size(of)}")};");
        Line("        return all;\n    }\n");
    });

    private void WriteLoad(WitType t)
    {
        Line($"    internal static {names.Type(t)} Load{Called(t)}(byte* at)");
        Line("    {");
        if (OneOf(t)) Lifted(t, "*at", p => Load(p, Plus("at", Payload(t))));
        else
        {
            var places = Places(Parts(t));
            Made(t, i => Load(Parts(t)[i], Plus("at", places[i])));
        }
        Line("    }\n");
    }

    private void Lifted(WitType t, string tag, Func<WitType, string> held)
    {
        if (t.Is("option"))
        {
            Line($"        return {tag} == 0 ? null : {held(t.First)};");
        }
        else if (t.Is("result"))
        {
            Line($"        return {tag} == 0 ? new({(t.Of[0] == null ? "null" : held(t.First))}, null) : new(default!, {held(t.Of[1]!)});");
        }
        else
        {
            var cases = api.Of(t).Members;
            Line($"        return {tag} switch");
            Line("        {");
            for (int i = 0; i < cases.Count; i++)
            {
                string name = $"{names.Type(t)}.{Names.Part(t.Name, cases[i].Name)}";
                Line($"            {(i == cases.Count - 1 ? "_" : i.ToString())} => {(cases[i].Type is { } p ? $"new {name}({held(p)})" : name)},");
            }
            Line("        };");
        }
    }

    private void Made(WitType t, Func<int, string> part)
    {
        if (t.Is("tuple"))
        {
            Line($"        return ({string.Join(", ", t.Of.Select((_, i) => part(i)))});");
            return;
        }
        var fields = api.Of(t).Members;
        Line($"        return new {names.Type(t)}");
        Line("        {");
        for (int i = 0; i < fields.Count; i++) Line($"            {Names.Part(t.Name, fields[i].Name)} = {part(i)},");
        Line("        };");
    }

    /// <summary>An expression for the value of this type that the numbers from <paramref name="at"/> on are (<c>n</c> or <c>n + 3</c>).</summary>
    public string Lift(WitType t, string at)
    {
        if (Plain(t)) return FromBits(t, Slot(at, 0));
        string room = $"(byte*){Slot(at, 0)}, (int){Slot(at, 1)}";
        if (t.Is("string")) return $"Host.Text({room})";
        if (Numbers(t)) return $"Room.Numbers<{Names.Arrays[t.First.Kind]}>({room})";
        if (t.Is("list")) return $"{LoadList(t)}({room})";
        return Method("Lift", t, () =>
        {
            Line($"    internal static {names.Type(t)} Lift{Called(t)}(long* n)");
            Line("    {");
            if (OneOf(t)) Lifted(t, "(int)n[0]", p => Lift(p, "n + 1"));
            else
            {
                var places = Slots(Parts(t));
                Made(t, i => Lift(Parts(t)[i], Plus("n", places[i])));
            }
            Line("    }\n");
        }) + $"({at})";
    }

    private List<int> Slots(IEnumerable<WitType> parts)
    {
        List<int> all = [];
        int at = 0;
        foreach (var p in parts)
        {
            all.Add(at);
            at += Flat(p).Length;
        }
        return all;
    }

    /// <summary>A statement that puts a value of this type at an address.</summary>
    public string Store(WitType t, string at, string value)
    {
        if (Plain(t))
        {
            return (t.Kind == "named" ? Size(t) switch { 1 => "u8", 2 => "u16", _ => "s32" } : t.Kind) switch
            {
                "bool" => $"*({at}) = (byte)({value} ? 1 : 0);",
                "u8" or "s8" => $"*({at}) = (byte){value};",
                "u16" or "s16" => $"*(ushort*)({at}) = (ushort){value};",
                "u64" or "s64" => $"*(long*)({at}) = {value};",
                "f32" => $"*(float*)({at}) = {value};",
                "f64" => $"*(double*)({at}) = {value};",
                _ => $"*(int*)({at}) = (int){value};",
            };
        }
        if (t.Is("string") || Numbers(t)) return $"Room.Put({at}, {value});";
        return Method("Store", t, () => WriteStore(t)) + $"({at}, {value});";
    }

    private void WriteStore(WitType t)
    {
        Line($"    internal static void Store{Called(t)}(byte* at, {names.Type(t)} value)");
        Line("    {");
        if (t.Is("list"))
        {
            Line($"        *(byte**)at = {Place(t)}(value);");
            Line("        *(int*)(at + 4) = value.Count;");
        }
        else if (OneOf(t))
        {
            Given(t, tag => $"*at = (byte){tag};", (p, held) => Store(p, Plus("at", Payload(t)), held));
        }
        else
        {
            var parts = Parts(t);
            var places = Places(parts);
            for (int i = 0; i < parts.Count; i++) Line("        " + Store(parts[i], Plus("at", places[i]), Part(t, i)));
        }
        Line("    }\n");
    }

    /// <summary>What is written of one of several: which it is, and what it holds.</summary>
    private void Given(WitType t, Func<string, string> tagged, Func<WitType, string, string> put)
    {
        if (t.Is("option"))
        {
            // (The memory may be of an earlier call.)
            Line($"        {tagged("(value == null ? 0 : 1)")}");
            Line($"        if (value != null) {put(t.First, names.IsValue(t.First) ? "value.Value" : "value")}");
            return;
        }
        if (t.Is("result")) throw new WrongException("plugins say no results but `result<_, string>`, which `Entry` does itself");
        Line($"        {tagged("value.Tag")}");
        var cases = api.Of(t).Members;
        if (cases.All(m => m.Type == null)) return;
        Line("        switch (value)");
        Line("        {");
        foreach (var m in cases)
        {
            if (m.Type is not { } p) continue;
            Line($"            case {names.Type(t)}.{Names.Part(t.Name, m.Name)} held:");
            Line($"                {put(p, "held.Value")}");
            Line("                break;");
        }
        Line("        }");
    }

    private string Part(WitType t, int i) => t.Is("tuple") ? $"value.Item{i + 1}" : $"value.{Names.Part(t.Name, api.Of(t).Members[i].Name)}";

    /// <summary>The method that puts what is in a list into memory and gives its address.</summary>
    private string Place(WitType t) => Method("Place", t, () =>
    {
        var of = t.First;
        Line($"    internal static byte* Place{Called(t)}({names.Type(t)} all)");
        Line("    {");
        Line($"        byte* start = Room.Take(all.Count * {Size(of)}, {Align(of)}), next = start;");
        Line("        for (int i = 0; i < all.Count; i++)");
        Line("        {");
        Line($"            {Store(of, "next", "all[i]")}");
        Line($"            next += {Size(of)};\n        }}");
        Line("        return start;\n    }\n");
    });

    /// <summary>A statement that makes the numbers from <paramref name="at"/> on (<c>n</c> or <c>n + 3</c>) of a value.</summary>
    public string Lower(WitType t, string at, string value)
    {
        if (Plain(t))
        {
            return $"{Slot(at, 0)} = " + (t.Kind switch
            {
                "bool" => $"{value} ? 1 : 0;",
                "u64" or "s64" => $"{value};",
                "f32" => $"BitConverter.SingleToUInt32Bits({value});",
                "f64" => $"BitConverter.DoubleToInt64Bits({value});",
                _ => $"(uint){value};",
            });
        }
        if (t.Is("string") || Numbers(t)) return $"Room.Put({at}, {value});";
        return Method("Lower", t, () =>
        {
            Line($"    internal static void Lower{Called(t)}(long* n, {names.Type(t)} value)");
            Line("    {");
            if (t.Is("list"))
            {
                Line($"        n[0] = (uint){Place(t)}(value);");
                Line("        n[1] = value.Count;");
            }
            else if (OneOf(t))
            {
                Given(t, tag => $"n[0] = {tag};", (p, held) => Lower(p, "n + 1", held));
            }
            else
            {
                var parts = Parts(t);
                var places = Slots(parts);
                for (int i = 0; i < parts.Count; i++) Line("        " + Lower(parts[i], Plus("n", places[i]), Part(t, i)));
            }
            Line("    }\n");
        }) + $"({at}, {value});";
    }
}
