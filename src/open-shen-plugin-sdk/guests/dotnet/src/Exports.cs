using OpenShen.Plugins;
using Wit = PluginWorld.wit.Imports.openShen.plugin.v0_1_0;

namespace PluginWorld;

/// <summary>The component's exports, handed to the class OpenShenPlugin names.</summary>
public partial class PluginWorldExportsImpl : IPluginWorldExports
{
    static readonly Plugin plugin = Create();

    private static partial Plugin Create();

    public static void Init(string config) => plugin.Init(new OpenShen.Plugins.Init(config), config);

    public static void OnEvent(Wit.IEventsImports.Event e) => plugin.OnEvent(OpenShen.Plugins.Event.From(e));

    public static Verdict OnCheck(Check check) => plugin.OnCheck(check);

    public static PacketAction OnPacket(Direction direction, PacketTarget target, ushort kind, byte[] body) =>
        plugin.OnPacket(direction, target, kind, body);

    public static void OnMessage(Message message) => plugin.OnMessage(message);

    public static byte[] OnRequest(Message message) => plugin.OnRequest(message);

    public static void OnReply(ulong ticket, Reply reply)
    {
        if (!Later.Resolve(ticket, reply))
            plugin.OnReply(ticket, reply);
    }

    public static void OnTimer(ulong id, ulong tag) => plugin.OnTimer(id, tag);

    public static Wit.ICommandsImports.CommandReply OnCommand(Wit.ICommandsImports.CommandCall call) =>
        plugin.OnCommand(new CommandCall(call)).Raw;

    public static LuaValues OnScriptCall(string name, ScriptContext cx, LuaValues args) =>
        plugin.OnScriptCall(name, cx, args);

    public static HttpReply OnHttp(HttpRequest request) => plugin.OnHttp(request);

    public static byte[] OnSnapshot() => plugin.OnSnapshot();

    public static void OnRestore(byte[] state) => plugin.OnRestore(state);

    public static void OnUnload() => plugin.OnUnload();
}
