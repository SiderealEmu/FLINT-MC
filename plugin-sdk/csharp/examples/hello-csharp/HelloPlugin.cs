/// <summary>Greets who joins, and has a command. Both work the same for Java and Bedrock players.</summary>
public sealed class HelloPlugin : Plugin
{
    public override void Enable()
    {
        Events.Join += player =>
        {
            // (They were here all along when the server has only been updated.)
            if (player.CarriedOver()) return;
            player.SendMessage($"§aWelcome, {player.Name}! §7You joined from {player.Edition} Edition.");
        };
        new Command("hello")
            .Description("Say hello")
            .Usage("/hello [name]")
            .Run(call => call.Reply($"§eHello, {call.Arg(0, call.Sender.Name)}!"));
        Log.Info("ready");
    }
}
