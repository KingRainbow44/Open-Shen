import { expect, it } from "bun:test";
import { join } from "node:path";

import { tempDir, writeJson } from "./testing.ts";
import { loadTextMap } from "./textMap.ts";

it("merges the split and medium text maps of one language and no other", async () => {
    const dump = await tempDir();
    const files = {
        "TextMapRU_0.json": { "1": "a" },
        "TextMapRU_1.json": { "2": "b" },
        "TextMap_MediumRU.json": { "3": "c" },
        "TextMapEN.json": { "4": "d" },
        "TextMap_MediumPT.json": { "5": "e" }
    };
    for (const [name, rows] of Object.entries(files)) {
        await writeJson(join(dump, "TextMap", name), rows);
    }

    const text = await loadTextMap(dump, "RU");

    expect([...text.entries()].sort()).toEqual([
        ["1", "a"],
        ["2", "b"],
        ["3", "c"]
    ]);
});
