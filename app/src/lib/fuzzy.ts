import Fuse from "fuse.js/basic";

/** For comparing texts: the case, «ё» and the kind of a slash do not matter. */
export function normalize(text: string): string {
  return text.toLowerCase().replaceAll("ё", "е").replaceAll("/", "\\");
}

/** Shorter words are searched for only as they are: with a mistake they fit too much. */
const FUZZY_LENGTH = 4;

/** Words that are more similar than this fit, from 0 (equal) to 1. */
const THRESHOLD = 0.4;

/** At most so many similar words, the best ones. */
const SIMILAR = 50;

/** Finds texts by words, also with a typo (SPEC-11 FR-11-04). */
export class TextIndex {
  /** One normalized text per entry. */
  private readonly texts: string[];
  /** Built by the first word that is nowhere: it takes much longer than the search. */
  private words: { entries: Map<string, number[]>; fuse: Fuse<string> } | undefined;

  constructor(entries: string[]) {
    this.texts = entries.map(normalize);
  }

  /**
   * 1 for every entry that has all the words of `query`, in any order; `undefined` for an empty
   * query. A typo is looked for only if nothing has the words as they are: fuse.js needs about a
   * second for 100,000 texts, but little for their words, and similar words do not get between
   * exact ones.
   */
  search(query: string): Uint8Array | undefined {
    const words = normalize(query).split(/\s+/).filter(Boolean);
    if (words.length === 0) {
      return undefined;
    }
    const exact = this.texts.map((text) => Number(words.every((word) => text.includes(word))));
    if (exact.includes(1)) {
      return Uint8Array.from(exact);
    }
    const found = new Uint8Array(this.texts.length).fill(1);
    for (const word of words) {
      const has = this.similar(word);
      found.forEach((fits, index) => {
        if (fits === 1 && !has[index]) {
          found[index] = 0;
        }
      });
    }
    return found;
  }

  /** The texts that have `word` or, if there are none, a similar one. */
  private similar(word: string): Uint8Array {
    const has = Uint8Array.from(this.texts, (text) => Number(text.includes(word)));
    if (has.includes(1) || word.length < FUZZY_LENGTH) {
      return has;
    }
    this.words ??= indexWords(this.texts);
    const { entries, fuse } = this.words;
    const similar = fuse
      .search(word)
      .filter(({ item }) => item.length >= word.length - 1)
      .slice(0, SIMILAR);
    for (const { item } of similar) {
      for (const index of entries.get(item) ?? []) {
        has[index] = 1;
      }
    }
    return has;
  }
}

function indexWords(texts: string[]) {
  const entries = new Map<string, number[]>();
  texts.forEach((text, index) => {
    for (const word of text.split(/[^\p{L}\p{N}]+/u)) {
      if (word.length < FUZZY_LENGTH - 1 || /^\d+$/.test(word)) {
        continue;
      }
      const list = entries.get(word);
      if (!list) {
        entries.set(word, [index]);
      } else if (list.at(-1) !== index) {
        list.push(index);
      }
    }
  });
  const fuse = new Fuse([...entries.keys()], { threshold: THRESHOLD, ignoreLocation: true });
  return { entries, fuse };
}
