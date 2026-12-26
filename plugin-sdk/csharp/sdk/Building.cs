namespace Flint;

/// <summary>
/// Boxes of blocks that are read and put down all at once, thousands at a time:
///
/// <code>
/// var before = Server.ReadBlocks(corner, otherCorner);
/// var after = before.Copy();
/// after.Replace("minecraft:dirt", "stone");
/// after.Place(corner);
/// // and back:
/// before.Place(corner);
/// </code>
///
/// Places are counted from its own corner with the smallest x, y and z.
/// </summary>
public sealed partial record BlockArea
{
    /// <summary>How many blocks go at a time.</summary>
    public const int Most = 1 << 20;

    /// <summary>An area in which no block is said yet: put down like this it changes nothing.</summary>
    [System.Diagnostics.CodeAnalysis.SetsRequiredMembers]
    public BlockArea(int width, int height, int depth) : this(width, height, depth, new ushort[checked(width * height * depth)]) => Palette = [""];

    /// <summary>Another one with the same blocks, to be changed by itself.</summary>
    public BlockArea Copy() => this with { Palette = [.. Palette], Blocks = [.. Blocks], Data = [.. Data] };

    /// <summary>A block's name with its namespace: <c>stone</c> and <c>minecraft:stone</c> are the same.</summary>
    private static string Full(string block) => block == "" || block.Contains(':') ? block : "minecraft:" + block;

    private static string KindOf(string block) => block.Split('[')[0];

    private int At(int x, int y, int z) => (uint)x < (uint)Width && (uint)y < (uint)Height && (uint)z < (uint)Depth ? x + (z + y * Depth) * Width : -1;

    /// <summary>The place of block <paramref name="i"/> of <see cref="Blocks"/>.</summary>
    public (int X, int Y, int Z) Position(int i) => (i % Width, i / (Width * Depth), i / Width % Depth);

    /// <summary>The number a block has in it, for <see cref="FillWith"/>: looking up a name takes longer than putting down a number.</summary>
    public ushort Kind(string block)
    {
        string name = Full(block);
        for (int i = 0; i < Palette.Count; i++)
        {
            if (Palette[i] == name) return (ushort)i;
        }
        if (Palette is not List<string> names) Palette = names = [.. Palette];
        names.Add(name);
        return (ushort)(names.Count - 1);
    }

    /// <summary>
    /// The block at a place: <c>stone</c>, <c>oak_stairs[facing=east]</c>. <c>""</c> is where none is said, or outside, and
    /// leaves what the world has there. Nothing happens to what is put outside the area.
    /// </summary>
    public string this[int x, int y, int z]
    {
        get => At(x, y, z) is >= 0 and var at && Blocks[at] < Palette.Count ? Palette[Blocks[at]] : "";
        set
        {
            int at = At(x, y, z);
            if (at < 0) return;
            Blocks[at] = Kind(value);
            Forget(d => d == at);
        }
    }

    private void Forget(Func<int, bool> which)
    {
        if (Data.Any(d => which(d.Item1))) Data = [.. Data.Where(d => !which(d.Item1))];
    }

    /// <summary>
    /// Says every block anew: <paramref name="block"/> gets x, y and z, and the number the block has now, and says the new one
    /// (see <see cref="Kind"/>).
    /// </summary>
    public void FillWith(Func<int, int, int, ushort, ushort> block)
    {
        var before = Data.Count > 0 ? [.. Blocks] : Blocks;
        int i = 0;
        for (int y = 0; y < Height; y++)
        {
            for (int z = 0; z < Depth; z++)
            {
                for (int x = 0; x < Width; x++, i++) Blocks[i] = block(x, y, z, Blocks[i]);
            }
        }
        Forget(d => before[d] != Blocks[d]);
    }

    /// <summary>Makes one block of all.</summary>
    public void Fill(string block)
    {
        ushort kind = Kind(block);
        FillWith((_, _, _, _) => kind);
    }

    /// <summary>
    /// Puts another block in the place of some. <paramref name="old"/> names them all (<c>minecraft:oak_stairs</c>) or only those
    /// that are just so (<c>minecraft:oak_stairs[facing=east,half=bottom,...]</c>). Returns how many there were.
    /// </summary>
    public int Replace(string old, string by)
    {
        old = Full(old);
        bool[] olds = [.. Palette.Select(name => name == old || !old.Contains('[') && KindOf(name) == old)];
        if (!olds.Contains(true)) return 0;
        ushort kind = Kind(by);
        int count = 0;
        FillWith((_, _, _, now) =>
        {
            if (now >= olds.Length || !olds[now]) return now;
            count++;
            return kind;
        });
        return count;
    }

    /// <summary>How many there are of each block, by its name without its properties, the most first.</summary>
    public IReadOnlyList<(string Block, int Count)> Count()
    {
        int[] each = new int[Palette.Count];
        foreach (ushort b in Blocks) each[b]++;
        return [.. Palette.Select((name, i) => (Block: KindOf(name), Count: each[i])).Where(b => b.Count > 0 && b.Block != "")
            .GroupBy(b => b.Block).Select(g => (Block: g.Key, Count: g.Sum(b => b.Count))).OrderByDescending(b => b.Count).ThenBy(b => b.Block, StringComparer.Ordinal)];
    }

    /// <summary>What a chest holds, a sign says and the like, as SNBT, or null.</summary>
    public string? Contents(int x, int y, int z)
    {
        int at = At(x, y, z);
        return Data.Where(d => d.Item1 == at).Select(d => d.Item2).FirstOrDefault();
    }

    /// <summary>What is in the chest at a place, as SNBT: <c>{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}</c>.</summary>
    public void SetContents(int x, int y, int z, string data)
    {
        int at = At(x, y, z);
        if (at >= 0) Data = [.. Data.Where(d => d.Item1 != at), (at, data)];
    }

    /// <summary>A piece of it, from a corner, of so many blocks along x, y and z. What would be outside is left out.</summary>
    public BlockArea Part((int X, int Y, int Z) from, (int X, int Y, int Z) size)
    {
        static (int, int) Cut(int from, int size, int whole)
        {
            int start = Math.Clamp(from, 0, whole);
            return (start, Math.Clamp(size, 0, whole - start));
        }
        var ((x0, width), (y0, height), (z0, depth)) = (Cut(from.X, size.X, Width), Cut(from.Y, size.Y, Height), Cut(from.Z, size.Z, Depth));
        // Only the names it needs, each with its new number.
        var names = new List<string>();
        var numbers = new int[Palette.Count];
        ushort[] blocks = new ushort[width * height * depth];
        int to = 0;
        for (int y = 0; y < height; y++)
        {
            for (int z = 0; z < depth; z++)
            {
                foreach (ushort b in Blocks.AsSpan(x0 + (z0 + z + (y0 + y) * Depth) * Width, width))
                {
                    if (numbers[b] == 0)
                    {
                        names.Add(Palette[b]);
                        numbers[b] = names.Count;
                    }
                    blocks[to++] = (ushort)(numbers[b] - 1);
                }
            }
        }
        var part = new BlockArea(width, height, depth, blocks) { Palette = names };
        var data = new List<(int, string)>();
        foreach (var (i, what) in Data)
        {
            var (x, y, z) = Position(i);
            if (part.At(x - x0, y - y0, z - z0) is >= 0 and var at) data.Add((at, what));
        }
        part.Data = data;
        return part;
    }

    /// <summary>
    /// Puts it into the world, its corner with the smallest x, y and z at <paramref name="at"/>, and returns how many blocks
    /// changed. All stays just as it was put (water does not flow) until something touches it, unless <paramref name="how"/>
    /// says otherwise, which can also turn and mirror it.
    /// </summary>
    public int Place(BlockPos at, AreaPlacing? how = null) => Server.SetBlocks(at, this, how ?? new());

    /// <summary>How far it goes along x, y and z once it is turned.</summary>
    public (int X, int Y, int Z) SizeTurned(TemplateTurn turn) => turn is TemplateTurn.Right or TemplateTurn.Left ? (Depth, Height, Width) : (Width, Height, Depth);
}

/// <summary>What the formats of buildings can say.</summary>
public static class BuildingFormats
{
    extension(BuildingFormat format)
    {
        /// <summary>How the names of such files end: <c>schem</c>.</summary>
        public string Ending => format switch
        {
            BuildingFormat.Schematic => "schem",
            BuildingFormat.Litematic => "litematic",
            BuildingFormat.Bedrock => "mcstructure",
            _ => "nbt",
        };

        /// <summary>By how the name of a file ends: <c>house.schem</c>, <c>.litematic</c>, <c>.nbt</c> or <c>.mcstructure</c>. Null: by none of them.</summary>
        public static BuildingFormat? Of(string file)
        {
            foreach (var one in Enum.GetValues<BuildingFormat>())
            {
                if (file.EndsWith("." + one.Ending, StringComparison.OrdinalIgnoreCase)) return one;
            }
            return null;
        }
    }
}

/// <summary>
/// Whole buildings: the files of other programs, and pieces of the world with what lives in them.
///
/// <code>
/// var house = Server.ReadBuilding(File.ReadAllBytes("/house.schem"));
/// house.Place(corner);
/// File.WriteAllBytes("/house.mcstructure", house.Write(BuildingFormat.Bedrock));
/// </code>
/// </summary>
public sealed partial record Building
{
    /// <summary>
    /// How wide, high and deep a part of something large is at most: chunks and their sections are 16 wide, so no part cuts one
    /// in two.
    /// </summary>
    private const int Widest = 32;

    /// <summary>The bytes of a file with it.</summary>
    public byte[] Write(BuildingFormat format) => Server.WriteBuilding(this, format);

    /// <summary>Keeps it as the template <c>&lt;plugin>:&lt;name></c>.</summary>
    public void Save(string name) => Server.SaveBuilding(name, this);

    /// <summary>
    /// Puts it into the world, its corner with the smallest x, y and z at <paramref name="at"/>, and returns how many blocks
    /// changed. One of more than <see cref="BlockArea.Most"/> blocks goes in <see cref="Parts"/>.
    /// </summary>
    public int Place(BlockPos at, AreaPlacing? how = null) => Server.PlaceBuilding(at, this, how ?? new());

    /// <summary>
    /// A large one cut into parts to put down over several ticks, so that the game goes on smoothly: each with the place where
    /// its own lowest corner goes when the whole is put down at <paramref name="at"/> like this. Place them all in this order
    /// with the same <paramref name="how"/>: the last ones hold what lives in it, which needs its walls.
    ///
    /// <code>
    /// foreach (var (corner, part) in house.Parts(at, how))
    /// {
    ///     part.Place(corner, how);
    ///     await Timers.Wait(1);
    /// }
    /// </code>
    /// </summary>
    public IReadOnlyList<(BlockPos At, Building Part)> Parts(BlockPos at, AreaPlacing? how = null)
    {
        // (What hangs over the edge is of the edge.)
        static bool Lies(double v, int from, int size, int whole)
        {
            int cell = Math.Clamp((int)Math.Floor(v), 0, Math.Max(whole, 1) - 1);
            return cell >= from && cell < from + size;
        }
        List<(BlockPos, Building)> parts = [], living = [];
        foreach (var (to, from, size) in Cuts(at, how ?? new()))
        {
            parts.Add((to, new Building(Area.Part(from, size))));
            if (from.Y > 0) continue;
            // What lives above this piece of its floor.
            List<BuildingEntity> entities = [.. Entities.Where(e => Lies(e.X, from.X, size.X, Area.Width) && Lies(e.Z, from.Z, size.Z, Area.Depth))
                .Select(e => e with { X = e.X - from.X, Z = e.Z - from.Z })];
            if (entities.Count > 0) living.Add((to with { Y = at.Y }, new Building(new BlockArea(size.X, 1, size.Z)) { Entities = entities }));
        }
        return [.. parts, .. living];
    }

    /// <summary>Where each part goes, its lowest corner in the area and its size there.</summary>
    private IEnumerable<(BlockPos To, (int X, int Y, int Z) From, (int X, int Y, int Z) Size)> Cuts(BlockPos at, AreaPlacing how)
    {
        if (Area.Blocks.Length == 0) yield break;
        // The pieces of one side: where each begins, counted from the start of the side, and how long it is.
        static List<(int From, int Long)> Pieces(int from, int length)
        {
            List<(int, int)> all = [];
            int end = from + length;
            for (int start = from, next; start < end; start = next)
            {
                next = Math.Min(((start >> 5) + 1) * Widest, end);
                all.Add((start - from, next - start));
            }
            return all;
        }
        var turned = Area.SizeTurned(how.Turn);
        foreach (var y in Pieces(at.Y, turned.Y))
        {
            foreach (var z in Pieces(at.Z, turned.Z))
            {
                foreach (var x in Pieces(at.X, turned.X))
                {
                    // Back to how it lies in the area: turned first, then mirrored.
                    var (fx, fz, width, depth) = how.Turn switch
                    {
                        TemplateTurn.Right => (z.From, Area.Depth - x.From - x.Long, z.Long, x.Long),
                        TemplateTurn.Around => (Area.Width - x.From - x.Long, Area.Depth - z.From - z.Long, x.Long, z.Long),
                        TemplateTurn.Left => (Area.Width - z.From - z.Long, x.From, z.Long, x.Long),
                        _ => (x.From, z.From, x.Long, z.Long),
                    };
                    if (how.Mirror == TemplateMirror.LeftRight) fz = Area.Depth - fz - depth;
                    if (how.Mirror == TemplateMirror.FrontBack) fx = Area.Width - fx - width;
                    yield return (at.Offset(x.From, y.From, z.From), (fx, y.From, fz), (width, y.Long, depth));
                }
            }
        }
    }
}
