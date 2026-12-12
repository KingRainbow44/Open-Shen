using PluginWorld;
using Wit = PluginWorld.wit.Imports.openShen.plugin.v0_1_0;

namespace OpenShen.Plugins;

/// <summary>A failed answer, its WIT error as Payload.</summary>
public sealed class ReplyException(object payload, string message) : Exception(message)
{
    public object Payload { get; } = payload;
}

/// <summary>Host calls that answer through OnReply, as tasks.</summary>
public static class Later
{
    static readonly Dictionary<ulong, TaskCompletionSource<Reply>> waiting = [];

    /// <summary>Completes once OnReply brings the answer to ticket `id`.</summary>
    public static Task<Reply> Ticket(ulong id)
    {
        var source = new TaskCompletionSource<Reply>();
        waiting[id] = source;
        return source.Task;
    }

    internal static bool Resolve(ulong id, Reply reply)
    {
        if (!waiting.Remove(id, out var source))
            return false;

        source.SetResult(reply);
        return true;
    }

    /// <summary>Runs `op` on `uid`, waiting on the router for another world.</summary>
    public static async Task<List<string>> RunOp(uint uid, AdminOp op)
    {
        var outcome = Game.RunOp(uid, op);
        if (outcome.Tag == OpOutcome.Tags.Done)
            return outcome.AsDone;

        var reply = Expect(await Ticket(outcome.AsPending), Reply.Tags.Op, "run-op");
        return Unwrap(reply.AsOp);
    }

    /// <summary>Waits for `toPlugin`'s answer; a `timeoutMs` of 0 waits 5 s, 30 s at most.</summary>
    public static async Task<byte[]> Request(
        string toPlugin,
        MessageTarget target,
        string channel,
        byte[] payload,
        uint timeoutMs
    )
    {
        var id = Wit.IMessagesImports.Request(toPlugin, target, channel, payload, timeoutMs);
        return Unwrap(Expect(await Ticket(id), Reply.Tags.Message, "a request").AsMessage);
    }

    public static async Task<KvEntry?> KvGet(string key) =>
        Unwrap(Expect(await Ticket(Wit.IStorageImports.KvGet(key)), Reply.Tags.Value, "kv-get").AsValue);

    /// <summary>Every row whose key starts with `prefix`, in key order.</summary>
    public static async Task<List<KvEntry>> KvList(string prefix) =>
        Unwrap(Expect(await Ticket(Wit.IStorageImports.KvList(prefix)), Reply.Tags.Entries, "kv-list").AsEntries);

    /// <summary>Fails when racing writers kept beating the put to the row.</summary>
    public static async Task KvPut(string key, byte[] value)
    {
        if (!await Written("kv-put", Wit.IStorageImports.KvPut(key, value)))
            throw new ReplyException(HostError.Failed("kv-put lost to racing writers"), "kv-put lost to racing writers");
    }

    public static async Task KvDelete(string key) => await Written("kv-delete", Wit.IStorageImports.KvDelete(key));

    /// <summary>Writes only at version `expected` (null: absent); false if another write won.</summary>
    public static Task<bool> KvCas(string key, ulong? expected, byte[]? value) =>
        Written("kv-cas", Wit.IStorageImports.KvCas(key, expected, value));

    static async Task<bool> Written(string call, ulong id) =>
        Unwrap(Expect(await Ticket(id), Reply.Tags.Written, call).AsWritten);

    static Reply Expect(Reply reply, byte tag, string call) =>
        reply.Tag == tag ? reply : throw new ReplyException(reply, $"{call} was answered with reply tag {reply.Tag}");

    static T Unwrap<T, E>(Result<T, E> answer) =>
        answer.IsOk ? answer.AsOk : throw new ReplyException(answer.AsErr!, $"the host answered with error tag {Tag(answer.AsErr)}");

    static object? Tag<E>(E error) => error switch
    {
        HostError host => host.Tag,
        OpError op => op.Tag,
        _ => null,
    };
}
