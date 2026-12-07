import type { Kind, TextEntry, WikiEffect } from "./extract.ts";
import { type WikiCache, category, page } from "./wikiCache.ts";

/** Character card pages carry no effect; their skills have pages of their own. */
const CATEGORY: Partial<Record<Kind, string>> = {
    card: "Genius Invokation TCG Cards",
    skill: "Character Card Skills"
};

const INFOBOX = "{{Genius Invokation TCG";
const EFFECT = /^\|[ \t]*effect[ \t]*=[ \t]*(.*)$/m;

/** The one title equal to `name` or `name (..)`, else the one naming `owner` in brackets. */
export function findTitle(
    titles: readonly string[],
    name: string,
    owner?: string
): string | undefined {
    const fitting = titles.filter(
        (title) => title === name || title.startsWith(`${name} (`)
    );
    if (fitting.length === 1) {
        return fitting[0];
    }

    if (owner === undefined) {
        return undefined;
    }

    const owned = fitting.filter((title) => title === `${name} (${owner})`);
    return owned.length === 1 ? owned[0] : undefined;
}

/** The raw `effect` of the page's card game infobox. */
export function infoboxEffect(wikitext: string): string | undefined {
    const start = wikitext.indexOf(INFOBOX);
    if (start === -1) {
        return undefined;
    }

    const end = wikitext.indexOf("\n}}", start);
    const infobox = wikitext.slice(start, end === -1 ? undefined : end);
    const effect = EFFECT.exec(infobox)?.[1]?.trim();

    return effect === "" ? undefined : effect;
}

/** Fills each card or skill text gap from the wiki, or lists its 7.2 namesakes instead. */
export async function fillGaps(
    entries: TextEntry[],
    cache: WikiCache
): Promise<number> {
    const owners = skillOwners(entries);
    let filled = 0;

    for (const entry of entries) {
        const gap = entry.description?.includes("$[") ?? true;
        const listing = CATEGORY[entry.kind];
        if (!gap || entry.name === undefined || listing === undefined) {
            continue;
        }

        const sameName = namesakes(entries, entry);
        if (sameName.length > 0) {
            entry.sameName = sameName;
            continue;
        }

        const owner = entry.kind === "skill" ? owners.get(entry.id) : undefined;
        const wiki = await wikiEffect(cache, listing, entry.name, owner);
        if (wiki !== undefined) {
            entry.wiki = wiki;
            filled += 1;
        }
    }

    return filled;
}

async function wikiEffect(
    cache: WikiCache,
    listing: string,
    name: string,
    owner: string | undefined
): Promise<WikiEffect | undefined> {
    const titles = await category(cache, listing);
    const title = findTitle(titles, name, owner);
    if (title === undefined) {
        return undefined;
    }

    const wikitext = await page(cache, title);
    const effect = wikitext === undefined ? undefined : infoboxEffect(wikitext);

    return effect === undefined ? undefined : { title, effect };
}

function namesakes(entries: TextEntry[], entry: TextEntry): number[] {
    return entries
        .filter(
            (other) =>
                other !== entry &&
                other.kind === entry.kind &&
                other.name === entry.name
        )
        .map((other) => other.id);
}

/** The first character card listing a skill, for skill pages titled `<skill> (<character>)`. */
function skillOwners(entries: TextEntry[]): Map<number, string> {
    const owners = new Map<number, string>();
    for (const entry of entries) {
        if (entry.kind !== "character" || entry.name === undefined) {
            continue;
        }

        for (const skill of entry.skills ?? []) {
            if (!owners.has(skill)) {
                owners.set(skill, entry.name);
            }
        }
    }

    return owners;
}
