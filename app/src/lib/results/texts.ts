import i18n from "../../i18n";
import { TextIndex } from "../fuzzy";
import { findingTitle } from "../finding-title";
import { targetText } from "./finding";
import { findingReason } from "./reason";
import type { Texts } from "./rows";
import type { Group, Tree } from "./tree";

/** The texts of `tree` in the language of the UI. */
export function treeTexts({ items, groups }: Tree): Texts {
  const { t } = i18n;
  // Asked for by every comparison of a sort.
  const reasons: string[] = [];
  return {
    items: items.map(({ finding }) => findingTitle(t, finding.title)),
    groups: groups.map(groupName),
    reason: ({ finding, index }) => (reasons[index] ??= t(`reason.${findingReason(finding)}`)),
  };
}

/** `texts` for the same findings in other groups. */
export function regroupedTexts(texts: Texts, { groups }: Tree): Texts {
  return { ...texts, groups: groups.map(groupName) };
}

function groupName({ app, category }: Group): string {
  if (app) {
    return app.name;
  }
  return i18n.t(category ? `category.${category}` : "screen.results.group.no_app");
}

/** For the search by the title, the app and the path (SPEC-11 FR-11-04). */
export function searchIndex({ items }: Tree, texts: Texts): TextIndex {
  return new TextIndex(
    items.map(
      ({ finding, index }) =>
        `${texts.items[index] ?? ""}\n${finding.app?.name ?? ""}\n${targetText(finding)}`,
    ),
  );
}
