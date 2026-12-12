using System;
using System.Collections.Generic;
using OpenShen.Plugins;

namespace Demo;

public sealed class DemoPlugin : Plugin
{
    const uint Primogem = 201;
    const uint LoginPrimogems = 160;
    const string LoggedIn = "logged-in";
    const ulong HourlyTag = 1;
    const ulong BatchTag = 2;
    // Under the 64 host calls with a side effect one call may make.
    const int MailsPerBatch = 50;
    const ulong BatchGapMs = 1000;

    static readonly ulong Hour = (ulong)TimeSpan.FromHours(1).TotalMilliseconds;

    static readonly SendMailOp Mail = new()
    {
        Title = "Hourly check-in",
        Content = "Thanks for playing on this server!",
        Sender = "Demo plugin",
    };

    // Service instance only. A count, since a co-op move can bring the login before the leave.
    readonly Dictionary<uint, int> worldsOf = [];
    readonly Queue<uint> unmailed = new();

    public override void Init(Init cx, string config)
    {
        cx.Listen(EventKind.PlayerLoggedIn, Mode.Sync);
        cx.Listen(EventKind.PlayerLeaving, Mode.Deferred);
        cx.Command(new CommandSpec("hello-world", "Says hello to whoever runs it."));
        if (cx.IsService)
            Host.SetTimer(Hour, TimerRepeat.Every, HourlyTag);
    }

    public override void OnEvent(Event e)
    {
        switch (e)
        {
            case Event.PlayerLoggedIn login:
                Try(() => Host.PostLocal(LocalTarget.Service(), LoggedIn, BitConverter.GetBytes(login.Uid)));
                Try(() => Game.RunOp(login.Uid, AdminOp.GrantItems(new ItemCount(Primogem, LoginPrimogems))));
                break;
            case Event.PlayerLeaving leaving:
                Count(leaving.Uid, -1);
                break;
        }
    }

    public override void OnMessage(Message message)
    {
        if (message.channel == LoggedIn)
            Count(BitConverter.ToUInt32(message.payload), 1);
    }

    public override CommandReply OnCommand(CommandCall call) =>
        CommandReply.Line(call.Caller is null ? "Hello, console!" : "Hello, player!");

    public override void OnTimer(ulong id, ulong tag)
    {
        if (tag == HourlyTag && unmailed.Count == 0)
        {
            foreach (var uid in worldsOf.Keys)
                unmailed.Enqueue(uid);
            MailBatch();
        }
        else if (tag == BatchTag)
        {
            MailBatch();
        }
    }

    void Count(uint uid, int by)
    {
        var worlds = worldsOf.GetValueOrDefault(uid) + by;
        if (worlds > 0)
            worldsOf[uid] = worlds;
        else
            worldsOf.Remove(uid);
    }

    // The rest wait a second, so a full server stays under the call and message limits.
    void MailBatch()
    {
        for (var sent = 0; sent < MailsPerBatch && unmailed.TryDequeue(out var uid); sent++)
            Try(() => Game.RunOp(uid, AdminOp.SendMail(Mail)));
        if (unmailed.Count > 0)
            Try(() => Host.SetTimer(BatchGapMs, TimerRepeat.Once, BatchTag));
    }

    // An error result throws, and an uncaught throw traps the instance.
    static void Try(Action call)
    {
        try
        {
            call();
        }
        catch (WitException error)
        {
            Host.Log(LogLevel.Warn, $"host call failed: {error.Value}");
        }
    }
}
