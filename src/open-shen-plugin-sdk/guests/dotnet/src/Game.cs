using Wit = PluginWorld.wit.Imports.openShen.plugin.v0_1_0;

namespace OpenShen.Plugins;

public enum TimerRepeat
{
    Once,
    Every,
}

public enum LogLevel
{
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

public static class Host
{
    public static PluginContext Context() => Wit.IHostImports.Context();

    public static void Log(LogLevel level, string message) =>
        Wit.IHostImports.Log((Wit.IHostImports.LogLevel)level, message);

    public static ulong NowMs() => Wit.IHostImports.NowMs();

    /// <summary>Calls OnTimer(id, tag) after `delayMs`, then every `delayMs` if repeating.</summary>
    public static ulong SetTimer(ulong delayMs, TimerRepeat repeat, ulong tag) =>
        Wit.IHostImports.SetTimer(delayMs, (Wit.IHostImports.TimerRepeat)repeat, tag);

    public static void CancelTimer(ulong id) => Wit.IHostImports.CancelTimer(id);

    /// <summary>To this plugin's service instance, or its instance for a world, in this process.</summary>
    public static void PostLocal(LocalTarget to, string channel, byte[] payload) =>
        Wit.IHostImports.PostLocal(to, channel, payload);
}

public static class Game
{
    /// <summary>Done in this world, or pending on a ticket when routed.</summary>
    public static OpOutcome RunOp(uint uid, AdminOp op) => Wit.IGameImports.RunOp(uid, op.Raw);

    public static uint[] PlayersInWorld() => Wit.IGameImports.PlayersInWorld();

    public static PlayerInfo? Player(uint uid) => Wit.IGameImports.Player(uid);

    public static uint CountItem(uint uid, uint item) => Wit.IGameImports.CountItem(uid, item);

    public static void SendSystemMessage(uint uid, string text) => Wit.IGameImports.SendSystemMessage(uid, text);
}

/// <summary>A thread instance serves many worlds: keep per-world state in WorldSet.</summary>
public static class Storage
{
    public static byte[]? WorldGet(string key) => Wit.IStorageImports.WorldGet(key);

    public static void WorldSet(string key, byte[]? value) => Wit.IStorageImports.WorldSet(key, value);

    public static byte[]? PlayerGet(uint uid) => Wit.IStorageImports.PlayerGet(uid);

    public static void PlayerSet(uint uid, byte[]? value) => Wit.IStorageImports.PlayerSet(uid, value);

    public static byte[]? LocalGet(string key) => Wit.IStorageImports.LocalGet(key);

    public static void LocalSet(string key, byte[]? value) => Wit.IStorageImports.LocalSet(key, value);
}

public sealed class AdminOp
{
    AdminOp(Wit.IGameImports.AdminOp raw) => Raw = raw;

    internal Wit.IGameImports.AdminOp Raw { get; }

    public static AdminOp GrantItems(params ItemCount[] items) => new(Wit.IGameImports.AdminOp.GrantItems([.. items]));

    public static AdminOp Teleport(TeleportOp op) => new(Wit.IGameImports.AdminOp.Teleport(op));

    public static AdminOp TeleportToPlayer(uint uid) => new(Wit.IGameImports.AdminOp.TeleportToPlayer(uid));

    public static AdminOp Spawn(SpawnOp op) => new(Wit.IGameImports.AdminOp.Spawn(op));

    public static AdminOp SetProp(SetPropOp op) => new(Wit.IGameImports.AdminOp.SetProp(op));

    public static AdminOp Quest(QuestOp op) => new(Wit.IGameImports.AdminOp.Quest(op));

    public static AdminOp Heal() => new(Wit.IGameImports.AdminOp.Heal());

    public static AdminOp Kick() => new(Wit.IGameImports.AdminOp.Kick());

    public static AdminOp Announce(AnnounceOp op) => new(Wit.IGameImports.AdminOp.Announce(op));

    public static AdminOp SendMail(SendMailOp mail) => new(Wit.IGameImports.AdminOp.SendMail(mail.ToWit()));

    public static AdminOp GrantProduct(GrantProductOp op) => new(Wit.IGameImports.AdminOp.GrantProduct(op));

    public static AdminOp UnlockMap(UnlockMapCategory category) => new(Wit.IGameImports.AdminOp.UnlockMap(category));

    public static AdminOp Godmode(bool on) => new(Wit.IGameImports.AdminOp.Godmode(on));
}

public sealed class SendMailOp
{
    public string Title { get; init; } = "";

    public string Content { get; init; } = "";

    public string Sender { get; init; } = "";

    public IReadOnlyList<ItemCount> Items { get; init; } = [];

    /// <summary>0 for multi's default.</summary>
    public uint ExpireDays { get; init; }

    /// <summary>0 for none.</summary>
    public uint ItemLimitType { get; init; }

    internal Wit.IGameImports.SendMailOp ToWit() =>
        new(Title, Content, Sender, [.. Items], ExpireDays, ItemLimitType);
}
