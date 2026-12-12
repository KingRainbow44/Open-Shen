using System;
using OpenShen.Plugins;

namespace Demo;

public sealed class DemoPlugin : Plugin
{
    const uint Primogem = 201;
    const uint LoginPrimogems = 160;
    const ulong MailTag = 1;
    const string MailArmed = "mail-armed";

    static readonly ulong Hour = (ulong)TimeSpan.FromHours(1).TotalMilliseconds;

    public override void Init(Init cx, string config)
    {
        cx.Listen(EventKind.PlayerLoggedIn, Mode.Sync);
        cx.Command(new CommandSpec("hello-world", "Says hello to whoever runs it."));
    }

    public override void OnEvent(Event e)
    {
        if (e is not Event.PlayerLoggedIn login)
            return;

        Game.RunOp(login.Uid, AdminOp.GrantItems(new ItemCount(Primogem, LoginPrimogems)));
        ArmHourlyMail();
    }

    public override CommandReply OnCommand(CommandCall call) =>
        CommandReply.Line(call.Caller is null ? "Hello, console!" : "Hello, player!");

    public override void OnTimer(ulong id, ulong tag)
    {
        if (tag != MailTag)
            return;

        var mail = new SendMailOp
        {
            Title = "Hourly check-in",
            Content = "Thanks for playing on this server!",
            Sender = "Demo plugin",
        };
        foreach (var uid in Game.PlayersInWorld())
            Game.RunOp(uid, AdminOp.SendMail(mail));
    }

    // A player is always in exactly one world, so one timer per world mails everyone online once.
    // Kept in world-local because a thread instance's own memory is shared by many worlds.
    static void ArmHourlyMail()
    {
        if (Storage.WorldGet(MailArmed) is not null)
            return;

        Host.SetTimer(Hour, TimerRepeat.Every, MailTag);
        Storage.WorldSet(MailArmed, [1]);
    }
}
