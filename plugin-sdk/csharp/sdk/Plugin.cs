namespace Flint;

/// <summary>
/// A plugin. One class of it is this:
///
/// <code>
/// public sealed class Welcome : Plugin
/// {
///     public override void Enable()
///     {
///         Events.Join += player => player.SendMessage($"Hello, {player.Name}!");
///     }
/// }
/// </code>
///
/// It is made anew each time the plugin starts, and once more for each job (<see cref="Jobs"/>) and for the land it makes.
/// </summary>
public abstract class Plugin
{
    /// <summary>
    /// What the plugin says about itself. The project file has most of that, and <see cref="Settings"/> bring themselves. What
    /// else there is goes in here: <c>about with { Needs = [new PluginNeed("bank")] }</c>.
    /// </summary>
    public virtual PluginInfo Info(PluginInfo about) => about;

    /// <summary>The items, blocks, recipes and whatever else the plugin adds to the game.</summary>
    public virtual Content Content() => new();

    /// <summary>The plugin starts. If this throws something, it does not run, and the log says why.</summary>
    public virtual void Enable() { }

    /// <summary>
    /// Makes a chunk of a world whose land is the plugin's own (see <see cref="LandChunk"/>). Other copies of the plugin do this
    /// on other cores, several at once, and nothing else is called there: they know the settings, but not what
    /// <see cref="Enable"/> did.
    /// </summary>
    public virtual void MakeChunk(LandChunk chunk) => noLand = true;

    private bool noLand;

    internal ChunkOutcome Chunk(WantedChunk wanted)
    {
        var chunk = new LandChunk(wanted);
        MakeChunk(chunk);
        return noLand ? ChunkOutcome.Unhandled : new ChunkOutcome.Made(chunk.Made());
    }

    /// <summary>The plugin stops. What it wrote to <see cref="Storage"/> and its files stays.</summary>
    public virtual void Disable() { }
}
