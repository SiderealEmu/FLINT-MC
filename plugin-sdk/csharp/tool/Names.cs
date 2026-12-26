namespace Flint.Tool;

/// <summary>How C# names what <c>flint.wit</c> has: <c>block-pos</c> is <c>BlockPos</c>.</summary>
sealed class Names(Api api)
{
    /// <summary>
    /// Numbers of up to 32 bits are <c>int</c>, as C# counts everything else with it. (No number of the API needs the last
    /// bit but colours, which come in arrays.)
    /// </summary>
    public static readonly Dictionary<string, string> Primitives = new()
    {
        ["bool"] = "bool", ["char"] = "char", ["f32"] = "float", ["f64"] = "double", ["u8"] = "int", ["s8"] = "int", ["u16"] = "int",
        ["s16"] = "int", ["u32"] = "int", ["s32"] = "int", ["u64"] = "long", ["s64"] = "long", ["string"] = "string",
    };

    /// <summary>Lists of these are arrays.</summary>
    public static readonly Dictionary<string, string> Arrays = new() { ["u8"] = "byte", ["u16"] = "ushort", ["u32"] = "uint", ["s32"] = "int" };

    private static readonly HashSet<string> Kept =
    [
        "abstract", "as", "base", "bool", "break", "byte", "case", "catch", "char", "checked", "class", "const", "continue", "decimal", "default",
        "delegate", "do", "double", "else", "enum", "event", "explicit", "extern", "false", "finally", "fixed", "float", "for", "foreach", "goto", "if",
        "implicit", "in", "int", "interface", "internal", "is", "lock", "long", "namespace", "new", "null", "object", "operator", "out", "override",
        "params", "private", "protected", "public", "readonly", "ref", "return", "sbyte", "sealed", "short", "sizeof", "stackalloc", "static", "string",
        "struct", "switch", "this", "throw", "true", "try", "typeof", "uint", "ulong", "unchecked", "unsafe", "ushort", "using", "virtual", "void",
        "volatile", "while",
    ];

    public static string Pascal(string name) => string.Concat(name.Split('-').Select(w => char.ToUpperInvariant(w[0]) + w[1..]));

    public static string Camel(string name)
    {
        string own = Pascal(name);
        own = char.ToLowerInvariant(own[0]) + own[1..];
        return Kept.Contains(own) ? "@" + own : own;
    }

    /// <summary>A field of a record, or a case of a variant. (What is called as its type itself C# does not allow.)</summary>
    public static string Part(string type, string name) => Pascal(name) == Pascal(type) ? Pascal(name) + "Value" : Pascal(name);

    /// <summary>The type as C# writes it.</summary>
    public string Type(WitType? t)
    {
        if (t == null) return "object";
        if (Primitives.TryGetValue(t.Kind, out string? plain)) return plain;
        return t.Kind switch
        {
            // (Within a type that has a case of the same name, the case would be meant.)
            "named" => "global::Flint." + Pascal(t.Name),
            "option" => Type(t.First) + "?",
            "list" => Arrays.TryGetValue(t.First.Kind, out string? array) ? array + "[]" : $"IReadOnlyList<{Type(t.First)}>",
            "tuple" => $"({string.Join(", ", t.Of.Select(Type))})",
            "result" => $"global::Flint.Result<{Type(t.First)}>",
            _ => throw new WrongException($"flint.wit: {t.Kind} is not known here"),
        };
    }

    /// <summary>Whether C# keeps it as a value, whose <c>?</c> has a <c>Value</c>.</summary>
    public bool IsValue(WitType t) => t.Kind is "tuple" || t.Kind != "string" && Primitives.ContainsKey(t.Kind) || api.Is(t, "enum") || api.Is(t, "flags");
}
