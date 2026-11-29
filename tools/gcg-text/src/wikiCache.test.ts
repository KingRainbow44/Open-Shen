import { afterEach, expect, it, jest, spyOn } from "bun:test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";

import { tempDir, writeJson } from "./testing.ts";
import {
    type WikiRequest,
    category,
    fandomRequest,
    page,
    slug
} from "./wikiCache.ts";

const offline: WikiRequest = async (params) => {
    throw new Error(`unexpected request ${JSON.stringify(params)}`);
};

it("names a cache file as the shared cache does", () => {
    expect(slug("Elemental Resonance: Woven Ice")).toBe(
        "Elemental_Resonance_Woven_Ice"
    );
    expect(slug('"Collective of Plenty" (Support Card)')).toBe(
        "Collective_of_Plenty_Support_Card"
    );
    expect(slug("A Boy's Letter")).toBe("A_Boy_s_Letter");
    expect(slug("Mon été")).toBe("Mon_t");
    expect(slug(" ")).toBe("_");
    expect(slug("a".repeat(200))).toBe("a".repeat(180));
});

it("reads a cached page without fetching", async () => {
    const root = await tempDir();
    await writeJson(join(root, "pages", "Sacred_Cryo_Pearl.json"), {
        title: "Sacred Cryo Pearl",
        wikitext: "{{Genius Invokation TCG Infobox}}"
    });

    const wikitext = await page(
        { root, request: offline },
        "Sacred Cryo Pearl"
    );

    expect(wikitext).toBe("{{Genius Invokation TCG Infobox}}");
});

it("fetches a missing page once and caches it as missing", async () => {
    const root = await tempDir();
    let requests = 0;
    const request: WikiRequest = async () => {
        requests += 1;
        return {
            error: {
                code: "missingtitle",
                info: "The page you specified doesn't exist."
            }
        };
    };

    const first = await page({ root, request }, "Ice Lotus");
    const second = await page({ root, request }, "Ice Lotus");

    const cached = JSON.parse(
        await readFile(join(root, "pages", "Ice_Lotus.json"), "utf8")
    );
    expect([first, second, requests]).toEqual([undefined, undefined, 1]);
    expect(cached).toMatchObject({ title: "Ice Lotus", missing: true });
});

it("refuses an API error other than a missing page and caches nothing", async () => {
    const root = await tempDir();
    const request: WikiRequest = async () => ({
        error: { code: "ratelimited", info: "You've exceeded your rate limit." }
    });

    await expect(page({ root, request }, "Ice Lotus")).rejects.toThrow(
        "You've exceeded your rate limit."
    );
    expect(await Bun.file(join(root, "pages", "Ice_Lotus.json")).exists()).toBe(
        false
    );
});

it("caches a fetched page under the title asked and the one it redirects to", async () => {
    const root = await tempDir();
    const request: WikiRequest = async (params) => {
        expect(params).toMatchObject({ action: "parse", page: "Ganyu card" });
        return {
            parse: {
                title: "Ganyu (Character Card)",
                wikitext: { "*": "{{Genius Invokation TCG Infobox}}" },
                categories: [{ "*": "Genius_Invokation_TCG_Cards" }]
            }
        };
    };

    const wikitext = await page({ root, request }, "Ganyu card");

    expect(wikitext).toBe("{{Genius Invokation TCG Infobox}}");
    const asked = await page({ root, request: offline }, "Ganyu card");
    const target = await page(
        { root, request: offline },
        "Ganyu (Character Card)"
    );
    expect([asked, target]).toEqual([wikitext, wikitext]);
});

it("fetches every batch of a category listing once", async () => {
    const root = await tempDir();
    const batches = [
        {
            query: { categorymembers: [{ title: "Ganyu (Character Card)" }] },
            continue: { cmcontinue: "next" }
        },
        { query: { categorymembers: [{ title: "Sacred Cryo Pearl" }] } }
    ];
    const asked: Record<string, string>[] = [];
    const request: WikiRequest = async (params) => {
        asked.push(params);
        return batches[asked.length - 1];
    };

    const titles = await category(
        { root, request },
        "Genius Invokation TCG Cards"
    );
    const again = await category(
        { root, request: offline },
        "Genius Invokation TCG Cards"
    );

    expect(titles).toEqual(["Ganyu (Character Card)", "Sacred Cryo Pearl"]);
    expect(again).toEqual(titles);
    expect(asked[0]).toMatchObject({
        cmtitle: "Category:Genius Invokation TCG Cards"
    });
    expect(asked[1]).toMatchObject({ cmcontinue: "next" });
});

afterEach(() => {
    jest.restoreAllMocks();
    jest.useRealTimers();
});

it("retries a request the wiki answered with a 5xx once, a second later", async () => {
    jest.useFakeTimers();
    const root = await tempDir();
    await writeJson(join(root, "meta", ".rate"), 0);

    const sent: number[] = [];
    const replies = [
        new Response("", { status: 503 }),
        Response.json({ parse: { title: "Ice Lotus" } })
    ];
    const answer = async () => {
        sent.push(Date.now());
        const reply = replies[sent.length - 1];
        if (reply === undefined) {
            throw new Error("a third request");
        }

        return reply;
    };
    spyOn(globalThis, "fetch").mockImplementation(
        Object.assign(answer, { preconnect: fetch.preconnect })
    );

    const reply = fandomRequest(root)({ action: "parse", page: "Ice Lotus" });
    let settled = false;
    reply.finally(() => (settled = true)).catch(() => undefined);
    while (!settled) {
        await new Promise((resume) => setImmediate(resume));
        jest.advanceTimersByTime(100);
    }

    expect(await reply).toEqual({ parse: { title: "Ice Lotus" } });
    expect(sent.length).toBe(2);
    expect((sent[1] ?? 0) - (sent[0] ?? 0)).toBeGreaterThanOrEqual(1000);
    const stamp = await readFile(join(root, "meta", ".rate"), "utf8");
    expect(Math.round(Number(stamp) * 1000)).toBeGreaterThanOrEqual(
        sent[1] ?? Infinity
    );
});
