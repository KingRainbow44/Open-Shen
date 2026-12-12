using Wit = PluginWorld.wit.Imports.openShen.plugin.v0_1_0;

namespace OpenShen.Plugins;

public enum Mode
{
    Sync,
    Deferred,
}

/// <summary>A server plugin; every export defaults to doing nothing, allowing or passing.</summary>
public abstract class Plugin
{
    const ushort HttpNotFound = 404;

    public virtual void Init(Init cx, string config) { }

    public virtual void OnEvent(Event e) { }

    /// <summary>Never awaits: the verdict is needed at once.</summary>
    public virtual Verdict OnCheck(Check check) => Verdict.Allow();

    public virtual PacketAction OnPacket(Direction direction, PacketTarget target, ushort kind, byte[] body) =>
        PacketAction.Pass();

    public virtual void OnMessage(Message message) { }

    public virtual byte[] OnRequest(Message message) => throw new WitException("no request handler", 0);

    /// <summary>Only the replies no awaited ticket takes.</summary>
    public virtual void OnReply(ulong ticket, Reply reply) { }

    public virtual void OnTimer(ulong id, ulong tag) { }

    public virtual CommandReply OnCommand(CommandCall call) =>
        CommandReply.Error("This plugin has no command handler.");

    public virtual LuaValues OnScriptCall(string name, ScriptContext cx, LuaValues args) =>
        throw new WitException("no script handler", 0);

    public virtual HttpReply OnHttp(HttpRequest request) =>
        HttpReply.Response(new HttpResponse(HttpNotFound, [], []));

    /// <summary>Before a hot reload; the bytes go to the replacement's OnRestore.</summary>
    public virtual byte[] OnSnapshot() => [];

    public virtual void OnRestore(byte[] state) { }

    public virtual void OnUnload() { }
}

/// <summary>Registers for Plugin.Init; only the service instance's calls reach the host.</summary>
public sealed class Init
{
    internal Init(string config)
    {
        Config = config;
        Context = Wit.IHostImports.Context();
    }

    public string Config { get; }

    public PluginContext Context { get; }

    public bool IsService => Context.instance.Tag == Wit.ITypesImports.InstanceKind.Tags.Service;

    public void Listen(EventKind kind, Mode mode = Mode.Sync)
    {
        if (IsService)
            Wit.IHostImports.Subscribe((Wit.IEventsImports.EventKind)kind, (Wit.IEventsImports.Mode)mode);
    }

    public void Check(CheckKind kind)
    {
        if (IsService)
            Wit.IHostImports.SubscribeCheck((Wit.IEventsImports.CheckKind)kind);
    }

    public void Command(CommandSpec spec)
    {
        if (IsService)
            Wit.ICommandsImports.Register(spec.ToWit());
    }

    /// <summary>`name` is a base message's snake-case name: `private_chat_notify`.</summary>
    public void Packet(string name, Direction direction)
    {
        if (IsService)
            Wit.IPacketsImports.Subscribe(name, direction);
    }

    /// <summary>Adds `ScriptLib.name` for scene Lua, answered by OnScriptCall.</summary>
    public void Define(string name)
    {
        if (IsService)
            Wit.IScriptImports.Define(name);
    }
}
