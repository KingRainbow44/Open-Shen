import { type Glossary, render } from "./placeholders.ts";
import type {
    CardRow,
    DeclaredValueSet,
    GcgTables,
    SkillRow,
    TextHash
} from "./tables.ts";
import type { TextMap } from "./textMap.ts";

export type Kind = "card" | "character" | "skill";

export interface WikiEffect {
    title: string;
    effect: string;
}

export interface TextEntry {
    kind: Kind;
    id: number;
    name?: string;
    description?: string;
    onTable?: string;
    skills?: number[];
    wiki?: WikiEffect;
}

/** One entry per card game row carrying text, sorted by kind then id. */
export function extract(tables: GcgTables, text: TextMap): TextEntry[] {
    const lookup = (hash: TextHash | undefined) =>
        hash === undefined ? undefined : text.get(String(hash));
    const glossary = glossaryOf(tables, lookup);
    const entries: TextEntry[] = [];

    for (const card of tables.cards) {
        entries.push(cardEntry("card", card, lookup, glossary));
    }
    for (const character of tables.characters) {
        entries.push(cardEntry("character", character, lookup, glossary));
    }
    for (const skill of tables.skills) {
        entries.push(skillEntry(skill, tables, lookup, glossary));
    }

    const written = entries.filter(
        (entry) => entry.name ?? entry.description ?? entry.onTable
    );
    return written.sort(byKindThenId);
}

type Lookup = (hash: TextHash | undefined) => string | undefined;

function glossaryOf(tables: GcgTables, lookup: Lookup): Glossary {
    const names = (rows: { id: number; nameTextMapHash?: TextHash }[]) =>
        namesById(rows.map((row) => [row.id, lookup(row.nameTextMapHash)]));
    const keywords = namesById(
        tables.keywords.map((row) => [row.id, lookup(row.titleTextMapHash)])
    );
    const elements = new Map<string, string>();
    for (const element of tables.elements) {
        const title = keywords.get(element.keywordId ?? 0);
        if (title !== undefined) {
            elements.set(element.type ?? "", title);
        }
    }

    return {
        cards: names(tables.cards),
        characters: names(tables.characters),
        skills: names(tables.skills),
        keywords,
        elements
    };
}

function namesById(pairs: [number, string | undefined][]): Map<number, string> {
    const names = new Map<number, string>();
    for (const [id, name] of pairs) {
        if (name !== undefined) {
            names.set(id, name);
        }
    }

    return names;
}

function cardEntry(
    kind: Kind,
    row: CardRow,
    lookup: Lookup,
    glossary: Glossary
): TextEntry {
    const text = (hash: TextHash | undefined) =>
        rendered(lookup(hash), glossary);
    const skills = row.skillList?.filter((id) => id !== 0) ?? [];

    return {
        kind,
        id: row.id,
        name: text(row.nameTextMapHash),
        description: text(row.descTextMapHash),
        onTable: text(row.descOnTableTextMapHash),
        skills: skills.length > 0 ? skills : undefined
    };
}

function skillEntry(
    row: SkillRow,
    tables: GcgTables,
    lookup: Lookup,
    glossary: Glossary
): TextEntry {
    const declared = tables.declaredValues.get(row.skillJson ?? "");
    const text = (hash: TextHash | undefined) =>
        rendered(lookup(hash), glossary, declared);

    return {
        kind: "skill",
        id: row.id,
        name: text(row.nameTextMapHash),
        description: text(row.descTextMapHash)
    };
}

function rendered(
    raw: string | undefined,
    glossary: Glossary,
    declared?: DeclaredValueSet
): string | undefined {
    const text =
        raw === undefined ? "" : render(raw, glossary, declared).trim();
    return text === "" ? undefined : text;
}

function byKindThenId(left: TextEntry, right: TextEntry): number {
    return left.kind.localeCompare(right.kind) || left.id - right.id;
}
