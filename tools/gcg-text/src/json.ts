/** A JSON file read as `T`; nothing checks the shape. */
export async function readJson<T>(path: string): Promise<T> {
    const value: unknown = await Bun.file(path).json();
    // The 7.2 dump and the wiki cache are trusted to hold the shape their reader names.
    return value as T;
}
