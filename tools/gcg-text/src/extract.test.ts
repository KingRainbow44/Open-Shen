import { expect, it } from "bun:test";

import { extract } from "./extract.ts";
import type { GcgTables } from "./tables.ts";

const tables: GcgTables = {
    cards: [
        {
            id: 331101,
            nameTextMapHash: 1,
            descTextMapHash: "2",
            skillList: [3311011]
        },
        { id: 81, skillList: [81] },
        {
            id: 111012,
            nameTextMapHash: 3,
            descTextMapHash: 4,
            descOnTableTextMapHash: 5
        }
    ],
    characters: [{ id: 1101, nameTextMapHash: 6, skillList: [11012] }],
    skills: [
        {
            id: 11012,
            nameTextMapHash: 7,
            descTextMapHash: 8,
            skillJson: "Char_Skill_11012"
        },
        { id: 10, skillJson: "_Global_LifeAsShield" }
    ],
    keywords: [],
    elements: [{ keywordId: 100 }],
    declaredValues: new Map([
        [
            "Char_Skill_11012",
            { "-2060930438": { $type: "GCGDeclaredValueDamage", value: 1 } }
        ]
    ])
};

const text = new Map([
    ["1", "Woven Ice"],
    ["2", "Create 1 Cryo Die."],
    ["3", "Ice Lotus"],
    ["4", "Decreases DMG taken by 1."],
    ["5", "Usages: $[G1]"],
    ["6", "Ganyu"],
    ["7", "Trail of the Qilin"],
    ["8", "Deals $[D__KEY__DAMAGE] DMG, creates 1 $[C111012]."]
]);

it("writes only card game rows that carry text, with their skills", () => {
    expect(extract(tables, text)).toEqual([
        {
            kind: "card",
            id: 111012,
            name: "Ice Lotus",
            description: "Decreases DMG taken by 1.",
            onTable: "Usages: $[G1]",
            unresolved: ["$[G1]"]
        },
        {
            kind: "card",
            id: 331101,
            name: "Woven Ice",
            description: "Create 1 Cryo Die.",
            skills: [3311011]
        },
        { kind: "character", id: 1101, name: "Ganyu", skills: [11012] },
        {
            kind: "skill",
            id: 11012,
            name: "Trail of the Qilin",
            description: "Deals 1 DMG, creates 1 Ice Lotus."
        }
    ]);
});

it("sorts entries by kind then id", () => {
    const shuffled = { ...tables, cards: [...tables.cards].reverse() };

    const order = extract(shuffled, text).map((entry) => [
        entry.kind,
        entry.id
    ]);

    expect(order).toEqual([
        ["card", 111012],
        ["card", 331101],
        ["character", 1101],
        ["skill", 11012]
    ]);
});

it("lists the placeholders and templates it left as written, once each", () => {
    const wanderer: GcgTables = {
        ...tables,
        cards: [],
        characters: [{ id: 1506, nameTextMapHash: 9, descTextMapHash: 10 }],
        skills: []
    };
    const named = new Map([
        ["9", "#{REALNAME[ID(1)|DELAYHANDLE(true)]}"],
        ["10", "$[C999] and $[C999] stay."]
    ]);

    expect(extract(wanderer, named)).toEqual([
        {
            kind: "character",
            id: 1506,
            name: "#{REALNAME[ID(1)|DELAYHANDLE(true)]}",
            description: "$[C999] and $[C999] stay.",
            unresolved: ["#{REALNAME[ID(1)|DELAYHANDLE(true)]}", "$[C999]"]
        }
    ]);
});
