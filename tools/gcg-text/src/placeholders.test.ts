import { expect, it } from "bun:test";

import { type Glossary, render, stringHash } from "./placeholders.ts";

const DAMAGE = "-2060930438";
const ELEMENT = "476224977";

const glossary: Glossary = {
    cards: new Map([[111012, "Ice Lotus"]]),
    characters: new Map([[1101, "Ganyu"]]),
    skills: new Map([[11013, "Frostflake Arrow"]]),
    keywords: new Map([
        [5, "<color=#FFFFFFFF>Piercing DMG</color>"],
        [
            53,
            "<color=#FFFFFFFF>Prepare Skill</color>|s1:<color=#FFFFFFFF>prepares</color>"
        ]
    ]),
    elements: new Map([
        ["", "{SPRITE_PRESET#2100}<color=#FFFFFFFF>Physical DMG</color>"],
        [
            "GCG_ELEMENT_CRYO",
            "{SPRITE_PRESET#2101}<color=#99FFFFFF>Cryo DMG</color>"
        ]
    ])
};

it("hashes a declared value key as the 7.2 sets do", () => {
    expect(String(stringHash("__KEY__DAMAGE"))).toBe(DAMAGE);
    expect(String(stringHash("__KEY__ELEMENT"))).toBe(ELEMENT);
});

it("resolves card, character, skill and keyword references to their names", () => {
    const raw =
        "$[A1101] uses $[S11013], deals 2 $[K5] and creates $[C111012].";

    expect(render(raw, glossary)).toBe(
        "Ganyu uses Frostflake Arrow, deals 2 Piercing DMG and creates Ice Lotus."
    );
});

it("picks a keyword title's variant when the reference names it", () => {
    expect(render("$[K53]: this character $[K53|s1]", glossary)).toBe(
        "Prepare Skill: this character prepares"
    );
});

it("writes a declared damage value and its element's keyword title", () => {
    const cryo = {
        [DAMAGE]: { $type: "GCGDeclaredValueDamage", value: 1 },
        [ELEMENT]: {
            $type: "GCGDeclaredValueElement",
            type: "Element",
            value: "GCG_ELEMENT_CRYO"
        }
    };
    const raw = "Deals $[D__KEY__DAMAGE] $[D__KEY__ELEMENT].";

    expect(render(raw, glossary, cryo)).toBe("Deals 1 Cryo DMG.");
});

it("leaves an element the set declares without a value as written", () => {
    const unset = {
        [DAMAGE]: { $type: "GCGDeclaredValueDamage", value: 2 },
        [ELEMENT]: { $type: "GCGDeclaredValueElement", type: "Element" }
    };

    expect(
        render("Deals $[D__KEY__DAMAGE] $[D__KEY__ELEMENT].", glossary, unset)
    ).toBe("Deals 2 $[D__KEY__ELEMENT].");
});

it("leaves a live counter and an unknown key as written", () => {
    const raw = "Consumed: $[G16121]. Deals $[D__KEY__DAMAGE_2] to $[C999].";

    expect(render(raw, glossary, {})).toBe(raw);
});

it("drops colour tags and sprites and turns literal newlines into newlines", () => {
    const raw =
        "Create 1 <color=#99FFFFFF>{SPRITE_PRESET#1101}Cryo Die</color>.\\n(In deck)";

    expect(render(raw, glossary)).toBe("Create 1 Cryo Die.\n(In deck)");
});
