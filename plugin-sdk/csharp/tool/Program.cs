using Flint.Tool;

// What a build of a plugin asks for (`../Flint.Plugin.targets`):
//   generate <flint.wit> <defaults.json> <folder>   the classes of the API
//   fit <runner> <flint.wit> <folder> <plugin> <impact> <file>   the plugin's file, of the assemblies in a folder
try
{
    switch (args)
    {
        case ["generate", var wit, var defaults, var folder]:
            Directory.CreateDirectory(folder);
            foreach (var (name, text) in Generate.All(Api.Read(File.ReadAllText(wit)), File.ReadAllText(defaults)))
            {
                string file = Path.Combine(folder, name);
                // (What is the same stays as old as it is, so that nothing is compiled for it.)
                if (!File.Exists(file) || File.ReadAllText(file) != text) File.WriteAllText(file, text);
            }
            return 0;
        case ["fit", var runner, var wit, var folder, var plugin, var impact, var file]:
            var names = Directory.GetFiles(folder).Select(f => Path.GetFileName(f)!).Where(f => f.EndsWith(".dll") || f.EndsWith(".pdb") && f != "Flint.Plugin.pdb").Order(StringComparer.Ordinal);
            var all = names.OrderBy(f => f != plugin + ".dll").Select(f => (f, File.ReadAllBytes(Path.Combine(folder, f)))).ToList();
            byte[] made = Fit.Together(File.ReadAllBytes(runner), File.ReadAllText(wit), all, impact);
            File.WriteAllBytes(file, made);
            Console.WriteLine($"{file}: {made.Length / 1e6:0.0} MB, plugin API {Api.Read(File.ReadAllText(wit)).Version}");
            return 0;
        default:
            Console.Error.WriteLine("flint-plugin generate <flint.wit> <defaults.json> <folder>\nflint-plugin fit <runner> <flint.wit> <folder> <plugin> <impact> <file>");
            return 2;
    }
}
catch (WrongException e)
{
    Console.Error.WriteLine($"flint-plugin: error FLINT: {e.Message}");
    return 1;
}
