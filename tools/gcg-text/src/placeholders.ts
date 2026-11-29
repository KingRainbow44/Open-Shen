import type { DeclaredValue, DeclaredValueSet } from "./tables.ts";

/** `$[K53|s1]`: a letter, an id or declared key, and an optional variant. */
const PLACEHOLDER = /\$\[([A-Z])([^\]|]*)(?:\|([^\]]*))?\]/g;
const COLOR_TAG = /<\/?color[^>]*>/g;
const SPRITE = /\{SPRITE_PRESET#\d+\}/g;

/** Raw names and titles by id, which `$[..]` placeholders resolve to. */
export interface Glossary {
    cards: ReadonlyMap<number, string>;
    characters: ReadonlyMap<number, string>;
    skills: ReadonlyMap<number, string>;
    /** Whole titles, variants included: `Prepare Skill|s1:prepares`. */
    keywords: ReadonlyMap<number, string>;
    /** Keyword title by element type, `""` for the typeless Physical row. */
    elements: ReadonlyMap<string, string>;
}

/** The 7.2 declared value key hash: `__KEY__DAMAGE` is -2060930438. */
export function stringHash(text: string): number {
    let hash = 0;
    for (const byte of new TextEncoder().encode(text)) {
        hash = (Math.imul(hash, 131) + byte) | 0;
    }

    return hash;
}

/** Resolves placeholders, then drops colour tags and sprites; unknown ones stay as written. */
export function render(
    raw: string,
    glossary: Glossary,
    declared?: DeclaredValueSet
): string {
    const resolved = raw.replace(
        PLACEHOLDER,
        (written: string, letter: string, body: string, variant?: string) => {
            const value = resolve(letter, body, variant, glossary, declared);
            return value ?? written;
        }
    );

    return resolved
        .replace(COLOR_TAG, "")
        .replace(SPRITE, "")
        .replaceAll("\\n", "\n");
}

function resolve(
    letter: string,
    body: string,
    variant: string | undefined,
    glossary: Glossary,
    declared: DeclaredValueSet | undefined
): string | undefined {
    const id = Number(body);
    switch (letter) {
        case "A":
            return glossary.characters.get(id);
        case "C":
            return glossary.cards.get(id);
        case "S":
            return glossary.skills.get(id);
        case "K":
            return keywordTitle(glossary.keywords.get(id), variant);
        case "D":
            return declaredValue(
                declared?.[String(stringHash(body))],
                glossary
            );
        default:
            return undefined;
    }
}

/** `Prepare Skill|s1:prepares`: the part before the first `|`, or the `s1:` one. */
function keywordTitle(title: string | undefined, variant: string | undefined) {
    const [plain, ...variants] = title?.split("|") ?? [];
    if (variant === undefined) {
        return plain;
    }

    const prefix = `${variant}:`;
    return variants
        .find((part) => part.startsWith(prefix))
        ?.slice(prefix.length);
}

function declaredValue(value: DeclaredValue | undefined, glossary: Glossary) {
    switch (value?.$type) {
        case "GCGDeclaredValueDamage":
            return String(value.value ?? 0);
        case "GCGDeclaredValueElement":
            return value.value === undefined
                ? undefined
                : glossary.elements.get(String(value.value));
        default:
            return undefined;
    }
}
