namespace Flint;

/// <summary>
/// A chunk of a world whose land the plugin makes (a <see cref="NewWorld"/> whose ground is its own). Blocks go by their place
/// in the world; what lies in another chunk is left out, so a tower at the edge can be built by each of the chunks it stands
/// in, whole.
///
/// <code>
/// public override void MakeChunk(LandChunk chunk)
/// {
///     var hills = new Noise(chunk.Seed, 4);
///     foreach (var (x, z) in chunk.Columns) chunk.Fill(x, z, chunk.MinY, 70 + (int)(hills.At(x / 200.0, z / 200.0) * 40), "stone");
///     chunk.Dress();
/// }
/// </code>
/// </summary>
public sealed class LandChunk
{
    private const string Air = "minecraft:air";

    private readonly WantedChunk wanted;
    private readonly List<string> palette = [Air];
    private readonly Dictionary<string, ushort> kinds = new() { [Air] = 0, ["air"] = 0 };
    private readonly List<(int, string)> contents = [];
    // Of the whole height, once there is one that is not air. (What grows bit by bit is copied each time.)
    private ushort[] blocks = [];
    // How many of them count: up to the highest layer with something in it.
    private int used;
    private byte[] biomes = [];
    private bool dressed;

    public LandChunk(WantedChunk wanted) => this.wanted = wanted;

    /// <summary>What <see cref="Events.MakeChunk"/> answers.</summary>
    public MadeChunk Made() => new(used == blocks.Length ? blocks : blocks[..used], biomes) { Palette = palette, Contents = contents, Dressed = dressed };

    /// <summary>The id of the world it is for: <c>mazes:hedge</c>.</summary>
    public string World => wanted.World;

    /// <summary>Which land: what the plugin gave with the world.</summary>
    public string Land => wanted.Land;

    public long Seed => wanted.Seed;

    /// <summary>Which chunk: its blocks begin at 16 times this.</summary>
    public int X => wanted.X;

    public int Z => wanted.Z;

    /// <summary>The lowest y there is.</summary>
    public int MinY => wanted.MinY;

    public int Height => wanted.Height;

    /// <summary>All its 256 columns, by their x and z in the world.</summary>
    public IEnumerable<(int X, int Z)> Columns
    {
        get
        {
            for (int i = 0; i < 256; i++) yield return (X * 16 + (i & 15), Z * 16 + (i >> 4));
        }
    }

    /// <summary>
    /// Dice for this chunk, which fall the same way whenever it is made. Another <paramref name="salt"/> for other things, so
    /// that one more tree does not move the treasure.
    /// </summary>
    public Dice Dice(int salt) => new(Seed, X, Z, salt);

    private ushort Kind(string block)
    {
        if (kinds.TryGetValue(block, out ushort kind)) return kind;
        kind = (ushort)palette.Count;
        palette.Add(block);
        kinds[block] = kind;
        return kind;
    }

    /// <summary>Where a block is in <c>blocks</c>, or -1: in another chunk.</summary>
    private int Place(int x, int y, int z)
    {
        int layer = y - MinY;
        if (x >> 4 != X || z >> 4 != Z || layer < 0 || layer >= Height) return -1;
        return layer * 256 + (z & 15) * 16 + (x & 15);
    }

    /// <summary>Room for the blocks of so many layers.</summary>
    private void UpTo(int layers)
    {
        if (blocks.Length == 0) blocks = new ushort[Height * 256];
        used = Math.Max(used, layers * 256);
    }

    /// <summary>A block somewhere in the world, as <see cref="Server.SetBlock"/> takes it (<c>oak_stairs[facing=east]</c>).</summary>
    public void Set(int x, int y, int z, string block)
    {
        int at = Place(x, y, z);
        if (at < 0) return;
        ushort kind = Kind(block);
        if (kind != 0) UpTo(at / 256 + 1);
        if (at < used) blocks[at] = kind;
    }

    /// <summary>Fills a column, from one y to another, both included.</summary>
    public void Fill(int x, int z, int from, int to, string block)
    {
        int low = Math.Max(Math.Min(from, to), MinY), high = Math.Min(Math.Max(from, to), MinY + Height - 1);
        int at = Place(x, low, z);
        if (low > high || at < 0) return;
        ushort kind = Kind(block);
        if (kind != 0) UpTo(high - MinY + 1);
        for (int end = Math.Min(at + (high - low) * 256 + 1, used); at < end; at += 256) blocks[at] = kind;
    }

    /// <summary>Fills all from one corner to the other, both included.</summary>
    public void FillBox(int x1, int y1, int z1, int x2, int y2, int z2, string block)
    {
        int left = Math.Max(Math.Min(x1, x2), X * 16), right = Math.Min(Math.Max(x1, x2), X * 16 + 15);
        int low = Math.Max(Math.Min(y1, y2), MinY), high = Math.Min(Math.Max(y1, y2), MinY + Height - 1);
        int back = Math.Max(Math.Min(z1, z2), Z * 16), front = Math.Min(Math.Max(z1, z2), Z * 16 + 15);
        if (left > right || low > high || back > front) return;
        ushort kind = Kind(block);
        if (kind != 0) UpTo(high - MinY + 1);
        for (int y = low; y <= high; y++)
        {
            for (int z = back; z <= front; z++)
            {
                int at = Place(left, y, z);
                if (at < used) blocks.AsSpan(at, right - left + 1).Fill(kind);
            }
        }
    }

    /// <summary>What was put there; null: it is in another chunk.</summary>
    public string? Get(int x, int y, int z)
    {
        int at = Place(x, y, z);
        return at < 0 ? null : at < used ? palette[blocks[at]] : Air;
    }

    /// <summary>The highest block of a column that is not air; null: there is none, or it is in another chunk.</summary>
    public int? Top(int x, int z)
    {
        int column = Place(x, MinY, z);
        for (int layer = used / 256 - 1; layer >= 0 && column >= 0; layer--)
        {
            if (blocks[layer * 256 + column] != 0) return MinY + layer;
        }
        return null;
    }

    /// <summary>
    /// What is in a block that was put there, or written on it, as <c>/data</c> shows it:
    /// <c>{LootTable:"minecraft:chests/simple_dungeon"}</c>.
    /// </summary>
    public void SetContents(int x, int y, int z, string data)
    {
        int at = Place(x, y, z);
        if (at >= 0 && at < used) contents.Add((at, data));
    }

    private static int Cell(int x, int z) => ((z & 15) >> 2) * 4 + ((x & 15) >> 2);

    /// <summary>
    /// The biome of a column, by its place in the list the plugin gave with the world. (Each four by four columns have one:
    /// what is said last counts.)
    /// </summary>
    public void SetBiome(int x, int z, byte biome)
    {
        if (Place(x, MinY, z) < 0) return;
        if (biomes.Length == 0) biomes = new byte[16];
        for (int at = Cell(x, z); at < biomes.Length; at += 16) biomes[at] = biome;
    }

    /// <summary>The biome at one height, as in a cave. (Each four by four by four blocks have one.)</summary>
    public void SetBiome(int x, int y, int z, byte biome)
    {
        if (Place(x, y, z) < 0) return;
        if (biomes.Length <= 16)
        {
            byte[] column = biomes;
            biomes = new byte[Height / 4 * 16];
            for (int at = 0; at < biomes.Length && column.Length > 0; at++) biomes[at] = column[at % 16];
        }
        biomes[(y - MinY) / 4 * 16 + Cell(x, z)] = biome;
    }

    /// <summary>
    /// Has the game put the ground on the <c>stone</c> that belongs to the biome: grass and earth, sand, snow, deepslate and
    /// bedrock far below. Everything that is not stone stays as it is.
    /// </summary>
    public void Dress() => dressed = true;
}

/// <summary>Dice that fall the same way each time they are thrown in the same place of the same world.</summary>
public sealed class Dice
{
    private uint state;

    /// <summary>Dice for a place: a chunk, a block, a cell of a maze. Another <paramref name="salt"/> for other things there.</summary>
    public Dice(long seed, int x, int z, int salt) => state = (uint)Noise.Hash(Noise.Fold(seed), x, salt, z);

    /// <summary>Any number there is, below zero too.</summary>
    public int Roll() => (int)Next();

    private uint Next()
    {
        unchecked
        {
            state += 0x6d2b79f5;
            uint t = (state ^ state >> 15) * (state | 1);
            t ^= t + (t ^ t >> 7) * (t | 61);
            return t ^ t >> 14;
        }
    }

    /// <summary>One of 0 up to <paramref name="n"/>, without <paramref name="n"/>.</summary>
    public int Below(int n) => (int)((ulong)Next() * (uint)n >> 32);

    /// <summary>Between two numbers, both included.</summary>
    public int Between(int low, int high) => low + Below(Math.Max(high - low, 0) + 1);

    /// <summary>True so often: 0.25 is one time in four.</summary>
    public bool Chance(double p) => Next() / 4294967296.0 < p;

    /// <summary>One of a list.</summary>
    public T Pick<T>(IReadOnlyList<T> of) => of[Below(of.Count)];
}

/// <summary>
/// Numbers between -1 and 1 that change smoothly from place to place, the same for the same seed: for hills, caves, and
/// whatever else has no edges (Perlin's noise). The SDKs for the other languages make the same ones.
///
/// <code>
/// var hills = new Noise(chunk.Seed, 4);
/// // Hills about 200 blocks wide and up to 40 high.
/// int top = 70 + (int)(hills.At(x / 200.0, z / 200.0) * 40);
/// </code>
/// </summary>
public sealed class Noise
{
    // The twelve directions from the middle of a cube to its edges, four of them twice.
    private static readonly double[] Directions =
    [
        1, 1, 0, -1, 1, 0, 1, -1, 0, -1, -1, 0, 1, 0, 1, -1, 0, 1, 1, 0, -1, -1, 0, -1,
        0, 1, 1, 0, -1, 1, 0, 1, -1, 0, -1, -1, 1, 1, 0, 0, -1, 1, -1, 1, 0, 0, -1, -1,
    ];

    // A cube of the noise, from one whole number to the next: where its eight corners point.
    private struct Cube
    {
        public int X, Y, Z;

        // How many corners are known: none, the four below, or all eight.
        public int Known;

        // Four bits for each, by dy * 4 + dz * 2 + dx: which of the directions.
        public int Corners;
    }

    private readonly int[] seeds;

    // The cubes that were asked for last, sixteen for each octave. (Land is asked for block by block, and hundreds of them
    // lie in the same cube.)
    private readonly Cube[] cubes;

    /// <summary>
    /// <paramref name="octaves"/> is how fine it gets: each next one is twice as fine as the one before and counts half as
    /// much. One is round hills, four or five are rough ones.
    /// </summary>
    public Noise(long seed, int octaves)
    {
        seeds = new int[Math.Max(octaves, 1)];
        for (int i = 0; i < seeds.Length; i++) seeds[i] = unchecked(Mix(Fold(seed) + i * (int)0x9e3779b9));
        cubes = new Cube[seeds.Length * 16];
    }

    /// <summary>On a plane. From one whole number to the next is about half a hill.</summary>
    public double At(double x, double z) => At(x, 0, z);

    /// <summary>In space: caves are where this is near 0, or higher than something.</summary>
    public double At(double x, double y, double z)
    {
        double sum = 0, most = 0, weight = 1, fine = 1;
        for (int i = 0; i < seeds.Length; i++)
        {
            sum += weight * Perlin(i, x * fine, y * fine, z * fine);
            most += weight;
            weight /= 2;
            fine *= 2;
        }
        return Math.Clamp(sum / most, -1, 1);
    }

    /// <summary>The last step of a hash: every bit of <paramref name="h"/> counts for all of what comes out.</summary>
    private static int Mix(int h)
    {
        unchecked
        {
            h = (h ^ h >>> 16) * (int)0x85ebca6b;
            h = (h ^ h >>> 13) * (int)0xc2b2ae35;
            return h ^ h >>> 16;
        }
    }

    /// <summary>A place and a seed as one number.</summary>
    internal static int Hash(int seed, int x, int y, int z) => unchecked(Mix(seed ^ x * (int)0x8da6b343 ^ y * (int)0xd8163841 ^ z * (int)0xcb1ab31f));

    internal static int Fold(long seed) => unchecked((int)seed ^ Mix((int)(seed >> 32)));

    private double Perlin(int octave, double x, double y, double z)
    {
        double x0 = Math.Floor(x), y0 = Math.Floor(y), z0 = Math.Floor(z);
        int ix = unchecked((int)(long)x0), iy = unchecked((int)(long)y0), iz = unchecked((int)(long)z0);
        x -= x0;
        y -= y0;
        z -= z0;
        // (On a plane there is nothing above to go towards.)
        int known = y == 0 ? 4 : 8;
        ref Cube cube = ref cubes[octave * 16 + (unchecked(ix + iy * 2) & 3) + (unchecked(iz + iy) & 3) * 4];
        if (cube.X != ix || cube.Z != iz || cube.Y != iy || cube.Known < known) cube = Look(seeds[octave], ix, iy, iz, known);
        double u = Ease(x), w = Ease(z);
        double low = Floor(cube.Corners, x, y, z, u, w);
        return known == 4 ? low : Between(low, Floor(cube.Corners >>> 16, x, y - 1, z, u, w), Ease(y));
    }

    /// <summary>A cube of which so many corners are known.</summary>
    private static Cube Look(int seed, int x, int y, int z, int known)
    {
        int corners = 0;
        for (int i = 0; i < known; i++) corners |= (Hash(seed, unchecked(x + (i & 1)), unchecked(y + (i >> 2)), unchecked(z + (i >> 1 & 1))) & 15) << i * 4;
        return new Cube { X = x, Y = y, Z = z, Known = known, Corners = corners };
    }

    private static double Floor(int corners, double x, double y, double z, double u, double w)
    {
        double near = Between(Corner(corners, x, y, z), Corner(corners >> 4, x - 1, y, z), u);
        double far = Between(Corner(corners >> 8, x, y, z - 1), Corner(corners >> 12, x - 1, y, z - 1), u);
        return Between(near, far, w);
    }

    private static double Corner(int direction, double x, double y, double z)
    {
        int to = (direction & 15) * 3;
        return Directions[to] * x + Directions[to + 1] * y + Directions[to + 2] * z;
    }

    private static double Ease(double t) => t * t * t * (t * (t * 6 - 15) + 10);

    private static double Between(double a, double b, double t) => a + (b - a) * t;
}
