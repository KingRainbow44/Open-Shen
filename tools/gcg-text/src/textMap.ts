import { readdir } from "node:fs/promises";
import { join } from "node:path";

import { readJson } from "./json.ts";

/** Text by hash, as the text map files key it. */
export type TextMap = Map<string, string>;

/** Merges `TextMap<lang>`, `TextMap_Medium<lang>` and their `_0`, `_1` splits. */
export async function loadTextMap(
    dump: string,
    lang: string
): Promise<TextMap> {
    const dir = join(dump, "TextMap");
    const ours = new RegExp(
        `^TextMap(_Medium)?${RegExp.escape(lang)}(_\\d+)?\\.json$`
    );
    const names = (await readdir(dir)).filter((name) => ours.test(name));
    if (names.length === 0) {
        throw new Error(`no text map for language ${lang} in ${dir}`);
    }

    const text: TextMap = new Map();
    for (const name of names.sort()) {
        const rows = await readJson<Record<string, string>>(join(dir, name));
        for (const [hash, value] of Object.entries(rows)) {
            text.set(hash, value);
        }
    }

    return text;
}
