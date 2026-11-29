import { expect, it } from "bun:test";
import { join } from "node:path";

import type { TextEntry } from "./extract.ts";
import { tempDir, writeJson } from "./testing.ts";
import { fillGaps, findTitle, infoboxEffect } from "./wiki.ts";
import type { WikiRequest } from "./wikiCache.ts";

const PEARL = `{{Genius Invokation TCG Infobox
|id          = 111011
|type        = Summon
|effect      = '''End Phase:''' Deal 1 {{Color|Cryo DMG}}.
|usage       = 2
}}
'''Sacred Cryo Pearl''' is a [[Summon]].`;

it("finds the one fitting title, or the one naming the skill's character", () => {
    const titles = [
        "Ganyu (Character Card)",
        "Aba Movo (Ice Shieldwall Mitachurl)",
        "Aba Movo (Rock Shieldwall Mitachurl)",
        "Paimon",
        "Paimon (Support Card)"
    ];

    expect(findTitle(titles, "Ganyu")).toBe("Ganyu (Character Card)");
    expect(findTitle(titles, "Gan")).toBeUndefined();
    expect(findTitle(titles, "Aba Movo")).toBeUndefined();
    expect(findTitle(titles, "Aba Movo", "Rock Shieldwall Mitachurl")).toBe(
        "Aba Movo (Rock Shieldwall Mitachurl)"
    );
    expect(findTitle(titles, "Paimon")).toBeUndefined();
});

it("reads the effect from a card game infobox", () => {
    const weapon = "{{Weapon Infobox\n|effect = Increases ATK.\n}}";
    const noEffect = "{{Genius Invokation TCG Infobox\n|type = Summon\n}}";

    expect(infoboxEffect(PEARL)).toBe(
        "'''End Phase:''' Deal 1 {{Color|Cryo DMG}}."
    );
    expect(infoboxEffect(weapon)).toBeUndefined();
    expect(infoboxEffect(noEffect)).toBeUndefined();
});

it("looks up the wiki only for cards and skills whose 7.2 text leaves a gap", async () => {
    const root = await tempDir();
    await writeJson(
        join(root, "meta", "cat_Genius_Invokation_TCG_Cards.json"),
        [
            "Sacred Cryo Pearl",
            "Woven Ice",
            "Rock Shieldwall Mitachurl (Character Card)"
        ]
    );
    await writeJson(join(root, "meta", "cat_Character_Card_Skills.json"), [
        "Aba Movo (Ice Shieldwall Mitachurl)",
        "Aba Movo (Rock Shieldwall Mitachurl)",
        "Frostflake Arrow (Character Card Skill)"
    ]);
    await writeJson(join(root, "pages", "Sacred_Cryo_Pearl.json"), {
        title: "Sacred Cryo Pearl",
        wikitext: PEARL
    });
    await writeJson(
        join(root, "pages", "Aba_Movo_Rock_Shieldwall_Mitachurl.json"),
        {
            title: "Aba Movo (Rock Shieldwall Mitachurl)",
            wikitext:
                "{{Genius Invokation TCG Skill Infobox\n|effect = Deals 2 {{Color|Physical DMG}}.\n}}"
        }
    );
    const offline: WikiRequest = async (params) => {
        throw new Error(`unexpected request ${JSON.stringify(params)}`);
    };
    const entries: TextEntry[] = [
        { kind: "card", id: 111011, name: "Sacred Cryo Pearl" },
        {
            kind: "card",
            id: 331101,
            name: "Woven Ice",
            description: "Create 1 Cryo Die."
        },
        { kind: "card", id: 81, description: "$[G1]" },
        {
            kind: "character",
            id: 2203,
            name: "Rock Shieldwall Mitachurl",
            skills: [22031]
        },
        {
            kind: "skill",
            id: 22031,
            name: "Aba Movo",
            description: "Deals $[D__KEY__DAMAGE_2] Physical DMG."
        },
        {
            kind: "skill",
            id: 11013,
            name: "Frostflake Arrow",
            description: "Deals 2 Cryo DMG."
        }
    ];

    const filled = await fillGaps(entries, { root, request: offline });

    expect(filled).toBe(2);
    expect(entries.map((entry) => entry.wiki)).toEqual([
        {
            title: "Sacred Cryo Pearl",
            effect: "'''End Phase:''' Deal 1 {{Color|Cryo DMG}}."
        },
        undefined,
        undefined,
        undefined,
        {
            title: "Aba Movo (Rock Shieldwall Mitachurl)",
            effect: "Deals 2 {{Color|Physical DMG}}."
        },
        undefined
    ]);
});

it("skips the wiki for a gap entry whose name another entry of its kind carries, naming them", async () => {
    const root = await tempDir();
    await writeJson(join(root, "meta", "cat_Character_Card_Skills.json"), [
        "Attacking Momentum"
    ]);
    const offline: WikiRequest = async (params) => {
        throw new Error(`unexpected request ${JSON.stringify(params)}`);
    };
    const entries: TextEntry[] = [
        {
            kind: "card",
            id: 1,
            name: "Attacking Momentum",
            description: "Deals 1 DMG."
        },
        {
            kind: "skill",
            id: 86043,
            name: "Attacking Momentum",
            description:
                "After an opposing character is defeated: gain 2 stacks."
        },
        { kind: "skill", id: 86044, name: "Attacking Momentum" },
        { kind: "skill", id: 86045, name: "Attacking Momentum" }
    ];

    const filled = await fillGaps(entries, { root, request: offline });

    expect(filled).toBe(0);
    expect(entries.map((entry) => [entry.wiki, entry.sameName])).toEqual([
        [undefined, undefined],
        [undefined, undefined],
        [undefined, [86043, 86045]],
        [undefined, [86043, 86044]]
    ]);
});

it("titles a skill two character cards list after the first of them", async () => {
    const root = await tempDir();
    await writeJson(join(root, "meta", "cat_Character_Card_Skills.json"), [
        "Aba Movo (Ice Shieldwall Mitachurl)",
        "Aba Movo (Rock Shieldwall Mitachurl)"
    ]);
    await writeJson(
        join(root, "pages", "Aba_Movo_Ice_Shieldwall_Mitachurl.json"),
        {
            title: "Aba Movo (Ice Shieldwall Mitachurl)",
            wikitext:
                "{{Genius Invokation TCG Skill Infobox\n|effect = Deals 2 {{Color|Physical DMG}}.\n}}"
        }
    );
    const offline: WikiRequest = async (params) => {
        throw new Error(`unexpected request ${JSON.stringify(params)}`);
    };
    const entries: TextEntry[] = [
        {
            kind: "character",
            id: 2202,
            name: "Ice Shieldwall Mitachurl",
            skills: [22031]
        },
        {
            kind: "character",
            id: 2203,
            name: "Rock Shieldwall Mitachurl",
            skills: [22031]
        },
        { kind: "skill", id: 22031, name: "Aba Movo" }
    ];

    await fillGaps(entries, { root, request: offline });

    expect(entries[2]?.wiki?.title).toBe("Aba Movo (Ice Shieldwall Mitachurl)");
});
