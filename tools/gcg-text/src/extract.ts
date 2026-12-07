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

const LEFT_AS_WRITTEN = /\$\[[^\]]*\]|#\{[^}]*\}/g;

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
    /** Placeholders and templates left as written: `$[D__KEY__ELEMENT]`, `#{REALNAME[..]}`. */
    unresolved?: string[];
    wiki?: WikiEffect;
    /** Other ids of this kind and name, set on a gap the wiki then skipped. */
    sameName?: number[];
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
    const name = text(row.nameTextMapHash);
    const description = text(row.descTextMapHash);
    const onTable = text(row.descOnTableTextMapHash);

    return {
        kind,
        id: row.id,
        name,
        description,
        onTable,
        skills: skills.length > 0 ? skills : undefined,
        unresolved: leftAsWritten([name, description, onTable])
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
    const name = text(row.nameTextMapHash);
    const description = text(row.descTextMapHash);

    return {
        kind: "skill",
        id: row.id,
        name,
        description,
        unresolved: leftAsWritten([name, description])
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

function leftAsWritten(texts: (string | undefined)[]): string[] | undefined {
    const left = new Set<string>();
    for (const text of texts) {
        for (const [written] of text?.matchAll(LEFT_AS_WRITTEN) ?? []) {
            left.add(written);
        }
    }

    return left.size > 0 ? [...left] : undefined;
}

function byKindThenId(left: TextEntry, right: TextEntry): number {
    return left.kind.localeCompare(right.kind) || left.id - right.id;
}
