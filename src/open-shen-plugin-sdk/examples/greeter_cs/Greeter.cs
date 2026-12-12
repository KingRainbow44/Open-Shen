using OpenShen.Plugins;

namespace Greeter;

/// <summary>Welcomes players on login and sends a gift with the async `gift` command.</summary>
public sealed class GreeterPlugin : Plugin
{
    // Mora.
    const uint GiftItem = 202;
    const uint GiftCount = 1000;

    public override void Init(Init cx, string config)
    {
        cx.Listen(EventKind.PlayerLoggedIn);
        cx.Command(new CommandSpec("gift", "Sends another player a welcome gift").Arg("to", ArgKind.Player).TargetsPlayer());
    }

    public override void OnEvent(Event e)
    {
        if (e is not Event.PlayerLoggedIn login)
            return;

        try
        {
            Game.SendSystemMessage(login.Uid, "Welcome back.");
        }
        catch (WitException failure)
        {
            Host.Log(LogLevel.Warn, $"no welcome for {login.Uid}: {failure.Value}");
        }
    }

    public override CommandReply OnCommand(CommandCall call)
    {
        if (call.Player("to") is not uint to)
            return CommandReply.Error("Name who gets the gift.");

        // The player may be in another world, so the op can answer through the router later.
        return CommandReply.Later(call, async () =>
        {
            await Later.RunOp(to, AdminOp.GrantItems(new ItemCount(GiftItem, GiftCount)));
            return $"Sent {to} the gift.";
        });
    }
}
