using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Text;

namespace Flint.Tool;

/// <summary>
/// Makes the plugin's file: a copy of the runner (<c>../runner</c>) with the plugin's assemblies in it, which asks the server
/// for what the plugin calls, and has a function for all that the server may call.
///
/// Between them and the runner a call is a number and a row of <c>long</c>s with what is given (<see cref="Abi"/>).
/// </summary>
static class Fit
{
    private const string Events = "events", Calls = "server";
    private const byte I32 = 0x7F, I64 = 0x7E, F32 = 0x7D, F64 = 0x7C;

    /// <param name="runner">The runner's file.</param>
    /// <param name="wit">The text of the plugin API.</param>
    /// <param name="files">The assemblies by their names, the plugin's own first.</param>
    /// <param name="impact">How much the plugin asks of a server, or empty.</param>
    public static byte[] Together(byte[] runner, string wit, IReadOnlyList<(string Name, byte[] Content)> files, string impact)
    {
        var api = Api.Read(wit);
        var abi = new Abi(api, new Names(api));
        var module = new Module(runner);
        var used = Used(files);

        // What the plugin asks for.
        List<(int Number, int Import, string Takes, string Gives)> asked = [];
        for (int i = 0; i < api.Functions.Count; i++)
        {
            var f = api.Functions[i];
            if (!used.Contains(Names.Pascal(f.Name))) continue;
            var (takes, gives) = Kind(abi, f, true);
            asked.Add((i, module.Import($"flint:plugin/{Calls}@{api.Version}", f.Name, Kinds(takes), Kinds(gives)), takes, gives));
        }
        module.Replace("flint_call", Dispatcher(api.Functions.Count, asked));

        // What it is told.
        int numbers = module.Exported("flint_numbers"), called = module.Exported("flint_called"), which = 0;
        foreach (var f in api.Called)
        {
            var (takes, gives) = Kind(abi, f, false);
            string name = which < Api.Own.Count ? f.Name : $"flint:plugin/{Events}@{api.Version}#{f.Name}";
            module.Export(name, Kinds(takes), Kinds(gives), Told(which++, takes, gives, module.Function(numbers), module.Function(called)));
        }
        module.Replace("flint_files", new Code().Op(0x41).Signed(module.Data(Packed(files))).End());
        module.Rename("flint_initialize", "_initialize");
        module.Keep("memory", "cabi_realloc", "cabi_realloc_adapter", "_initialize");

        module.Section("flint-wit", Encoding.UTF8.GetBytes(Bare(wit)));
        if (impact != "") module.Section("flint:impact", Encoding.UTF8.GetBytes(impact));
        return module.Whole();
    }

    /// <summary>What of <c>Flint.Server</c> is left when what nobody calls was taken out.</summary>
    private static HashSet<string> Used(IReadOnlyList<(string Name, byte[] Content)> files)
    {
        using var file = new PEReader(new MemoryStream(files.First(f => f.Name == "Flint.Plugin.dll").Content));
        var read = file.GetMetadataReader();
        foreach (var handle in read.TypeDefinitions)
        {
            var type = read.GetTypeDefinition(handle);
            if (read.GetString(type.Name) != "Server" || read.GetString(type.Namespace) != "Flint") continue;
            return [.. type.GetMethods().Select(m => read.GetString(read.GetMethodDefinition(m).Name))];
        }
        return [];
    }

    /// <summary>What a function of the API takes and gives as WebAssembly has it, a letter for each number.</summary>
    private static (string Takes, string Gives) Kind(Abi abi, Function f, bool asked)
    {
        string takes = abi.Flat(f.Params.Select(p => p.Type!)), gives = f.Result == null ? "" : abi.Flat(f.Result);
        if (takes.Length > Generate.Most) takes = "i";
        if (gives.Length <= 1) return (takes, gives);
        // (More than one number lies in memory: where, says who asks, or the answer.)
        return asked ? (takes + "i", "") : (takes, "i");
    }

    private static byte[] Kinds(string letters) => [.. letters.Select(c => c switch { 'i' => I32, 'l' => I64, 'f' => F32, _ => F64 })];

    /// <summary>
    /// <c>flint_call(which, numbers)</c>: a block for each function, one in the other, so that a jump to the end of one is
    /// where its function is called.
    /// </summary>
    private static Code Dispatcher(int count, List<(int Number, int Import, string Takes, string Gives)> asked)
    {
        var code = new Code();
        for (int i = 0; i <= asked.Count; i++) code.Op(0x02).Op(0x40);
        // (The innermost is of the first. A number that nothing in the plugin has is one of the outermost.)
        var places = asked.Select((a, i) => (a.Number, i)).ToDictionary(p => p.Number, p => p.i);
        code.Op(0x20).Number(0).Op(0x0E).Number(count);
        for (int i = 0; i < count; i++) code.Number(places.GetValueOrDefault(i, asked.Count));
        code.Number(asked.Count).End();
        foreach (var (_, import, takes, gives) in asked)
        {
            if (gives != "") code.Op(0x20).Number(1);
            for (int i = 0; i < takes.Length; i++) code.Op(0x20).Number(1).Load(takes[i], i);
            code.Op(0x10).Number(import);
            if (gives != "") code.Store(gives[0]);
            code.Op(0x0F).End();
        }
        return code.Op(0x00).End();
    }

    /// <summary>A function that the server calls: puts what it is given where the runner has room for that, and hands it on.</summary>
    private static Code Told(int which, string takes, string gives, int numbers, int called)
    {
        int row = takes.Length;
        var code = new Code(I32).Op(0x10).Number(numbers).Op(0x21).Number(row);
        for (int i = 0; i < takes.Length; i++) code.Op(0x20).Number(row).Op(0x20).Number(i).Store(takes[i], i);
        code.Op(0x41).Signed(which).Op(0x20).Number(row).Op(0x10).Number(called);
        if (gives != "") code.Op(0x20).Number(row).Load(gives[0], 0);
        return code.End();
    }

    /// <summary>The files in a row: how many, of each where its name, its content begin and how long that is, then all that.</summary>
    private static byte[] Packed(IReadOnlyList<(string Name, byte[] Content)> files)
    {
        using var all = new MemoryStream();
        using var writes = new BinaryWriter(all);
        int at = 4 + files.Count * 12;
        List<(int Name, int Content)> places = [];
        foreach (var (name, content) in files)
        {
            int named = at;
            at = (at + Encoding.UTF8.GetByteCount(name) + 1 + 15) & -16;
            places.Add((named, at));
            at += content.Length;
        }
        writes.Write(files.Count);
        for (int i = 0; i < files.Count; i++)
        {
            writes.Write(places[i].Name);
            writes.Write(places[i].Content);
            writes.Write(files[i].Content.Length);
        }
        for (int i = 0; i < files.Count; i++)
        {
            writes.Write(Encoding.UTF8.GetBytes(files[i].Name));
            // (With a zero at its end, as C has texts.)
            writes.Write(new byte[places[i].Content - (int)all.Length]);
            writes.Write(files[i].Content);
        }
        return all.ToArray();
    }

    /// <summary>The API without its comments, but for what they say to Flint itself.</summary>
    private static string Bare(string wit) => string.Concat(wit.Split('\n').Select(l => l.Trim()).Where(l => l != "" && (!l.StartsWith("//") || l.Contains("@older:"))).Select(l => l + "\n"));
}
