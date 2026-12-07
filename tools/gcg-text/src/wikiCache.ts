import { FFIType, dlopen } from "bun:ffi";
import {
    type FileHandle,
    mkdir,
    open,
    rename,
    writeFile
} from "node:fs/promises";
import { dirname, join } from "node:path";

import { readJson } from "./json.ts";

/** Sends one wiki API query; injected so tests never touch the network. */
export type WikiRequest = (params: Record<string, string>) => Promise<unknown>;

export interface WikiCache {
    root: string;
    request: WikiRequest;
}

interface CachedPage {
    title: string;
    requested?: string;
    wikitext?: string;
    categories?: string[];
    missing?: boolean;
    error?: string;
    fetched: number;
}

interface ParseReply {
    error?: { code?: string; info?: string };
    parse?: {
        title: string;
        wikitext: { "*": string };
        categories?: { "*": string }[];
    };
}

interface CategoryReply {
    query: { categorymembers: { title: string }[] };
    continue?: { cmcontinue: string };
}

const API = "https://genshin-impact.fandom.com/api.php";
const USER_AGENT = "gcg-text/1.0";
const MS_PER_SECOND = 1000;
const REQUEST_GAP_MS = 1000;
const REQUEST_TIMEOUT_MS = 30_000;
const SERVER_ERROR = 500;
const SLUG_LENGTH = 180;
const LOCK_EX = 2;
const STAMP_BYTES = 64;

// Linux only, as is the flock the other cache users take on `meta/.rate`.
const libc = dlopen("libc.so.6", {
    flock: { args: [FFIType.i32, FFIType.i32], returns: FFIType.i32 }
});

/** The cache's file name for a title; other cache users rely on the same rule. */
export function slug(title: string): string {
    const name = title
        .trim()
        .replace(/[^A-Za-z0-9._-]+/g, "_")
        .replace(/^_+|_+$/g, "")
        .slice(0, SLUG_LENGTH);

    return name === "" ? "_" : name;
}

/** The page's wikitext, or undefined when the wiki has no such page. */
export async function page(
    cache: WikiCache,
    title: string
): Promise<string | undefined> {
    const path = pagePath(cache, title);
    const cached = await readCached<CachedPage>(path);
    if (cached !== undefined) {
        return cached.wikitext;
    }

    // Parse replies are trusted to follow the API's documented shape.
    const reply = (await cache.request({
        action: "parse",
        page: title,
        prop: "wikitext|categories",
        redirects: "1"
    })) as ParseReply;
    const fetched = Math.floor(Date.now() / MS_PER_SECOND);
    if (reply.error?.code === "missingtitle") {
        const error = reply.error.info;
        await writeCached(path, { title, missing: true, error, fetched });
        return undefined;
    }

    if (reply.parse === undefined) {
        throw new Error(
            `wiki API refused ${title}: ${reply.error?.info ?? "no parse"}`
        );
    }

    const found: CachedPage = {
        title: reply.parse.title,
        requested: title,
        wikitext: reply.parse.wikitext["*"],
        categories: reply.parse.categories?.map((entry) => entry["*"]) ?? [],
        fetched
    };
    await writeCached(path, found);
    if (slug(found.title) !== slug(title)) {
        await writeCached(pagePath(cache, found.title), found);
    }

    return found.wikitext;
}

/** Every page title in `Category:<name>`. */
export async function category(
    cache: WikiCache,
    name: string
): Promise<string[]> {
    const path = join(cache.root, "meta", `cat_${slug(name)}.json`);
    const cached = await readCached<string[]>(path);
    if (cached !== undefined) {
        return cached;
    }

    const titles: string[] = [];
    let next: Record<string, string> = {};

    for (;;) {
        // Category replies are trusted to follow the API's documented shape.
        const reply = (await cache.request({
            action: "query",
            list: "categorymembers",
            cmtitle: `Category:${name}`,
            cmlimit: "500",
            ...next
        })) as CategoryReply;
        titles.push(
            ...reply.query.categorymembers.map((member) => member.title)
        );
        if (reply.continue === undefined) {
            break;
        }

        next = { cmcontinue: reply.continue.cmcontinue };
    }

    await writeCached(path, titles);

    return titles;
}

/** Queries the Fandom API, one request a second across every user of the cache. */
export function fandomRequest(root: string): WikiRequest {
    const rateFile = join(root, "meta", ".rate");

    return async (params) => {
        const query = new URLSearchParams({ ...params, format: "json" });
        await mkdir(dirname(rateFile), { recursive: true });

        const rate = await open(rateFile, "a+");
        try {
            if (libc.symbols.flock(rate.fd, LOCK_EX) !== 0) {
                throw new Error(`could not lock ${rateFile}`);
            }

            const url = `${API}?${query}`;
            let response = await spacedFetch(rate, url);
            if (response.status >= SERVER_ERROR) {
                response = await spacedFetch(rate, url);
            }

            if (!response.ok) {
                throw new Error(
                    `wiki API answered ${response.status} for ${query}`
                );
            }

            const reply: unknown = await response.json();
            return reply;
        } finally {
            await rate.close();
        }
    };
}

/** Waits out the gap since the stamp in `rate`, fetches, then stamps; `rate` must be locked. */
async function spacedFetch(rate: FileHandle, url: string): Promise<Response> {
    const stamp = Buffer.alloc(STAMP_BYTES);
    const { bytesRead } = await rate.read(stamp, 0, stamp.length, 0);
    const last = Number(stamp.toString("utf8", 0, bytesRead));
    const wait = last * MS_PER_SECOND + REQUEST_GAP_MS - Date.now();
    if (wait > 0) {
        await Bun.sleep(wait);
    }

    try {
        return await fetch(url, {
            headers: { "User-Agent": USER_AGENT },
            signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS)
        });
    } finally {
        await rate.truncate(0);
        await rate.write(String(Date.now() / MS_PER_SECOND), 0);
    }
}

function pagePath(cache: WikiCache, title: string): string {
    return join(cache.root, "pages", `${slug(title)}.json`);
}

async function readCached<T>(path: string): Promise<T | undefined> {
    if (!(await Bun.file(path).exists())) {
        return undefined;
    }

    return readJson<T>(path);
}

/** Writes beside `path`, then renames, so a reader never sees half a file. */
async function writeCached(path: string, value: unknown): Promise<void> {
    const partial = `${path}.${process.pid}.tmp`;
    await mkdir(dirname(path), { recursive: true });
    await writeFile(partial, JSON.stringify(value, null, 1));
    await rename(partial, path);
}
