import { mkdir, readFile, writeFile } from "node:fs/promises";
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
    error?: { info?: string };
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
const REQUEST_GAP_MS = 1000;
const SLUG_LENGTH = 180;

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
    const fetched = Math.floor(Date.now() / 1000);
    if (reply.parse === undefined) {
        const error = reply.error?.info;
        await writeCached(path, { title, missing: true, error, fetched });
        return undefined;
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
        // Without the lock the other cache users take, two processes may share a second.
        const last = Number(await readFile(rateFile, "utf8").catch(() => "0"));
        const wait = last * 1000 + REQUEST_GAP_MS - Date.now();
        if (wait > 0) {
            await Bun.sleep(wait);
        }

        const query = new URLSearchParams({ ...params, format: "json" });
        const response = await fetch(`${API}?${query}`, {
            headers: { "User-Agent": USER_AGENT }
        });
        await mkdir(join(root, "meta"), { recursive: true });
        await writeFile(rateFile, String(Date.now() / 1000));
        if (!response.ok) {
            throw new Error(
                `wiki API answered ${response.status} for ${query}`
            );
        }

        return response.json();
    };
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

async function writeCached(path: string, value: unknown): Promise<void> {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, JSON.stringify(value, null, 1));
}
