import { parseArgs } from "node:util";

import { extract } from "./extract.ts";
import { loadTables } from "./tables.ts";
import { loadTextMap } from "./textMap.ts";
import { fillGaps } from "./wiki.ts";
import { fandomRequest } from "./wikiCache.ts";

const USAGE =
    "usage: bun run src/main.ts --dump <dir> --wiki-cache <dir> --out <file> [--lang EN]";

const { values } = parseArgs({
    options: {
        dump: { type: "string" },
        "wiki-cache": { type: "string" },
        out: { type: "string" },
        lang: { type: "string", default: "EN" }
    }
});
const { dump, out, lang } = values;
const wikiRoot = values["wiki-cache"];
if (dump === undefined || wikiRoot === undefined || out === undefined) {
    console.error(USAGE);
    process.exit(2);
}

const [tables, text] = await Promise.all([
    loadTables(dump),
    loadTextMap(dump, lang)
]);
const entries = extract(tables, text);

// Wiki titles are English, so another language's names would never match one.
const filled =
    lang === "EN"
        ? await fillGaps(entries, {
              root: wikiRoot,
              request: fandomRequest(wikiRoot)
          })
        : 0;

await Bun.write(out, `${JSON.stringify(entries, null, 2)}\n`);
console.log(
    `${entries.length} entries written to ${out}, ${filled} with wiki text`
);
