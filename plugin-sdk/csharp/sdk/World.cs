using System.Text;

namespace Flint;

// What the classes made from flint.wit have besides.

public sealed partial record BlockPos
{
    /// <summary>The same place, moved by this much.</summary>
    public BlockPos Offset(int dx, int dy, int dz) => this with { X = X + dx, Y = Y + dy, Z = Z + dz };

    /// <summary>The place beside it.</summary>
    public BlockPos Next(Direction to, int far = 1)
    {
        var (dx, dy, dz) = to.Step;
        return Offset(dx * far, dy * far, dz * far);
    }

    public BlockPos Up(int far = 1) => Offset(0, far, 0);

    public BlockPos Down(int far = 1) => Offset(0, -far, 0);

    /// <summary>The middle of the block.</summary>
    public Location Center => new(X + 0.5, Y + 0.5, Z + 0.5) { Dimension = Dimension };

    /// <summary>The block that is there, such as <c>minecraft:oak_stairs[facing=east,...]</c>.</summary>
    public string Block
    {
        get => Server.GetBlock(this);
        set => Server.SetBlock(this, value);
    }
}

public sealed partial record Location
{
    /// <summary>The same place, moved by this much.</summary>
    public Location Offset(double dx, double dy, double dz) => this with { X = X + dx, Y = Y + dy, Z = Z + dz };

    /// <summary>The place without its dimension and without where it looks.</summary>
    public Vec3 Point => new(X, Y, Z);

    /// <summary>The place of the block it is in.</summary>
    public BlockPos BlockPos => new((int)Math.Floor(X), (int)Math.Floor(Y), (int)Math.Floor(Z)) { Dimension = Dimension };

    /// <summary>The way its yaw and pitch look, one block long.</summary>
    public Vec3 Direction
    {
        get
        {
            double turn = Yaw * Math.PI / 180, tilt = Pitch * Math.PI / 180;
            return new(-Math.Sin(turn) * Math.Cos(tilt), -Math.Sin(tilt), Math.Cos(turn) * Math.Cos(tilt));
        }
    }

    /// <summary>The same place, turned to look at a point (of the same dimension).</summary>
    public Location Facing(Vec3 at)
    {
        var way = at - Point;
        return this with { Yaw = (float)(Math.Atan2(-way.X, way.Z) * 180 / Math.PI), Pitch = (float)(Math.Atan2(-way.Y, Math.Sqrt(way.X * way.X + way.Z * way.Z)) * 180 / Math.PI) };
    }

    /// <summary>How far away another place is, in blocks: endlessly far if it is in another dimension.</summary>
    public double Distance(Location other) => Dimension == other.Dimension ? (other.Point - Point).Length : double.PositiveInfinity;
}

public sealed partial record Vec3
{
    public static Vec3 operator +(Vec3 a, Vec3 b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);

    public static Vec3 operator -(Vec3 a, Vec3 b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);

    public static Vec3 operator *(Vec3 a, double by) => new(a.X * by, a.Y * by, a.Z * by);

    public double Length => Math.Sqrt(X * X + Y * Y + Z * Z);

    /// <summary>The same way, one block long. (Nothing at all stays as it is.)</summary>
    public Vec3 Normalized => Length > 0 ? this * (1 / Length) : this;
}

/// <summary>What directions can say.</summary>
public static class Directions
{
    extension(Direction d)
    {
        /// <summary>What one block this way adds to x, y and z.</summary>
        public (int X, int Y, int Z) Step => d switch
        {
            Direction.Down => (0, -1, 0),
            Direction.Up => (0, 1, 0),
            Direction.North => (0, 0, -1),
            Direction.South => (0, 0, 1),
            Direction.West => (-1, 0, 0),
            _ => (1, 0, 0),
        };

        /// <summary>The other way. (The two of a pair are one after the other.)</summary>
        public Direction Opposite => (Direction)((int)d ^ 1);
    }
}

public abstract partial record Dimension
{
    /// <summary>Its id, such as <c>minecraft:the_nether</c>.</summary>
    public string Id => Server.Dimensions().FirstOrDefault(d => d.Dimension == this)?.Id ?? "minecraft:overworld";

    /// <summary>The dimension with this id, <c>minecraft:</c> left out or not; null if the world has none.</summary>
    public static Dimension? Named(string id) => Server.Dimensions().FirstOrDefault(d => d.Id == id || d.Id == "minecraft:" + id)?.Dimension;
}

public abstract partial record CommandSender
{
    /// <summary>The player it is, or null.</summary>
    public global::Flint.Player? AsPlayer => (this as Player)?.Value;

    /// <summary>What to call them: the player's name, or "Server".</summary>
    public string Name => AsPlayer?.Name ?? "Server";
}

public sealed partial record ItemStack
{
    /// <summary>So many of an item.</summary>
    [System.Diagnostics.CodeAnalysis.SetsRequiredMembers]
    public ItemStack(string id, int count) : this(id) => Count = count;
}

public sealed partial record HttpRequest
{
    /// <summary>The same request with one more header.</summary>
    public HttpRequest With(string header, string value) => this with { Headers = [.. Headers, (header, value)] };

    /// <summary>The same request with JSON to send.</summary>
    public HttpRequest Json(string body) => With("content-type", "application/json") with { Body = Encoding.UTF8.GetBytes(body) };
}

public sealed partial record HttpResponse
{
    /// <summary>Whether it is a success (200 to 299).</summary>
    public bool Ok => Status is >= 200 and < 300;

    public string Text => Encoding.UTF8.GetString(Body);

    /// <summary>What a header says, or null.</summary>
    public string? Header(string name) => Headers.Where(h => h.Item1.Equals(name, StringComparison.OrdinalIgnoreCase)).Select(h => h.Item2).FirstOrDefault();
}
