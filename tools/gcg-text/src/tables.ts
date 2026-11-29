import { readdir } from "node:fs/promises";
import { basename, join } from "node:path";

import { readJson } from "./json.ts";

/** A text map hash; the dump writes some as digit strings. */
export type TextHash = number | string;

/** A `GCGCardExcelConfigData` or `GCGCharExcelConfigData` row. */
export interface CardRow {
    id: number;
    nameTextMapHash?: TextHash;
    descTextMapHash?: TextHash;
    descOnTableTextMapHash?: TextHash;
    skillList?: number[];
}

export interface SkillRow {
    id: number;
    nameTextMapHash?: TextHash;
    descTextMapHash?: TextHash;
    skillJson?: string;
}

export interface KeywordRow {
    id: number;
    titleTextMapHash?: TextHash;
}

/** Physical is the row with no `type`. */
export interface ElementRow {
    type?: string;
    keywordId?: number;
}

export interface DeclaredValue {
    $type?: string;
    type?: string;
    value?: number | string;
}

/** `{"-2060930438": {"$type": "GCGDeclaredValueDamage", "value": 1}}`: by signed key hash. */
export type DeclaredValueSet = Record<string, DeclaredValue>;

export interface GcgTables {
    cards: CardRow[];
    characters: CardRow[];
    skills: SkillRow[];
    keywords: KeywordRow[];
    elements: ElementRow[];
    /** By the set's `name`, which is the skill's `skillJson`. */
    declaredValues: Map<string, DeclaredValueSet>;
}

interface DeclaredValueFile {
    name?: string;
    declaredValueMap?: DeclaredValueSet;
}

const EXCEL_DIR = "ExcelBinOutput";
const DECLARED_VALUE_DIR = "BinOutput/GCG/Gcg_DeclaredValueSet";

export async function loadTables(dump: string): Promise<GcgTables> {
    const excel = (table: string) =>
        join(dump, EXCEL_DIR, `${table}ExcelConfigData.json`);
    const [cards, characters, skills, keywords, elements] = await Promise.all([
        readJson<CardRow[]>(excel("GCGCard")),
        readJson<CardRow[]>(excel("GCGChar")),
        readJson<SkillRow[]>(excel("GCGSkill")),
        readJson<KeywordRow[]>(excel("GCGKeyword")),
        readJson<ElementRow[]>(excel("GCGElement"))
    ]);

    return {
        cards,
        characters,
        skills,
        keywords,
        elements,
        declaredValues: await loadDeclaredValues(join(dump, DECLARED_VALUE_DIR))
    };
}

async function loadDeclaredValues(
    dir: string
): Promise<Map<string, DeclaredValueSet>> {
    const sets = new Map<string, DeclaredValueSet>();
    for (const name of await readdir(dir)) {
        if (!name.endsWith(".json")) {
            continue;
        }

        const file = await readJson<DeclaredValueFile>(join(dir, name));
        sets.set(
            file.name ?? basename(name, ".json"),
            file.declaredValueMap ?? {}
        );
    }

    return sets;
}
