using Wit = PluginWorld.wit.Imports.openShen.plugin.v0_1_0;

namespace OpenShen.Plugins;

public enum ArgKind
{
    Int,
    Float,
    Word,
    Rest,
    Item,
    Avatar,
    Quest,
    Player,
}

public sealed class CommandSpec(string path, string summary)
{
    readonly List<Wit.ICommandsImports.ArgSpec> args = [];
    bool targetsPlayer;

    /// <summary>Space-separated words, such as `event start`.</summary>
    public string Path { get; } = path;

    public string Summary { get; } = summary;

    public CommandSpec Arg(string name, ArgKind kind, bool optional = false)
    {
        args.Add(new(name, (Wit.ICommandsImports.ArgKind)kind, optional));
        return this;
    }

    /// <summary>Runs on the target player's world or thread instance.</summary>
    public CommandSpec TargetsPlayer()
    {
        targetsPlayer = true;
        return this;
    }

    internal Wit.ICommandsImports.CommandSpec ToWit() => new([.. Path.Split(' ')], Summary, args, targetsPlayer);
}

public sealed class CommandCall
{
    readonly Wit.ICommandsImports.CommandCall raw;

    internal CommandCall(Wit.ICommandsImports.CommandCall raw) => this.raw = raw;

    public ulong Id => raw.id;

    public IReadOnlyList<string> Path => raw.path;

    /// <summary>The player who ran it; null from the console.</summary>
    public uint? Caller => raw.caller;

    public uint? Target => raw.target;

    public ArgValue? Arg(string name)
    {
        foreach (var arg in raw.args)
        {
            if (arg.name == name)
                return arg.value;
        }

        return null;
    }

    public uint? Player(string name) =>
        Arg(name) is { Tag: ArgValue.Tags.Player } value ? value.AsPlayer : null;
}

public sealed class CommandReply
{
    CommandReply(Wit.ICommandsImports.CommandReply raw) => Raw = raw;

    internal Wit.ICommandsImports.CommandReply Raw { get; }

    public static CommandReply Line(string text) =>
        new(Wit.ICommandsImports.CommandReply.Output(Output(Wit.ITypesImports.CommandStatus.SUCCESS, text)));

    public static CommandReply Error(string text) =>
        new(Wit.ICommandsImports.CommandReply.Output(Output(Wit.ITypesImports.CommandStatus.ERROR, text)));

    /// <summary>Answers pending now and sends the line `work` returns once it finishes.</summary>
    public static CommandReply Later(CommandCall call, Func<Task<string>> work)
    {
        _ = Answer(call.Id, work);
        return new(Wit.ICommandsImports.CommandReply.Pending());
    }

    static async Task Answer(ulong id, Func<Task<string>> work)
    {
        Wit.ICommandsImports.CommandOutput output;
        try
        {
            output = Output(Wit.ITypesImports.CommandStatus.SUCCESS, await work());
        }
        catch (Exception failure)
        {
            output = Output(Wit.ITypesImports.CommandStatus.ERROR, failure.Message);
        }

        Wit.ICommandsImports.Reply(id, output);
    }

    static Wit.ICommandsImports.CommandOutput Output(Wit.ITypesImports.CommandStatus status, string text) =>
        new(status, [new([new(text, Wit.ICommandsImports.TextStyle.PLAIN)])]);
}
