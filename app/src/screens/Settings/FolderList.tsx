import { useMutation } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useChangeSetting, type Queue } from "../../api/settings";
import type { SettingChange } from "../../bindings";
import { Button } from "../../components/Button";
import { pickFolder } from "../../lib/pick-folder";
import { isListed } from "./listed";
import { PatternField } from "./PatternField";
import { Saved, SaveError, type Save } from "./save";

/** A line of the config. */
export interface Row {
  /** As it is in the config. */
  value: string;
  /** The folder, if the line is just one. */
  folder: string | null;
  /** As the user sees it. */
  name: string;
  content: ReactNode;
}

interface Props {
  title: string;
  /** What the list does. */
  hint?: string;
  /** Instead of the rows if there are none. */
  empty: string;
  /** Above the rows. */
  warning?: ReactNode;
  rows: Row[];
  remove: (value: string) => SettingChange;
  removeLabel: string;
  /** Without it nothing can be added here. */
  addFolder?: (path: string) => SettingChange;
  folderQueue?: Queue;
  addPattern?: (glob: string) => SettingChange;
  disabled: boolean;
}

/**
 * Folders and patterns of a setting. A row disappears without a question: it is as easy to add
 * it again. The focus goes to the next row, not to its button: a key that is held down must
 * not remove them all.
 */
export function FolderList(props: Props) {
  const { title, hint, empty, warning, remove, removeLabel, disabled } = props;
  const { addFolder, folderQueue, addPattern } = props;
  const { t } = useTranslation();
  const heading = useId();
  // Each has its own: a mutation tells only about its last call.
  const removal = useChangeSetting();
  const folder = useChangeSetting(folderQueue);
  const pattern = useChangeSetting();
  const pick = useMutation({ mutationFn: () => pickFolder(title) });
  // What is said beside the title; the number tells one time from another.
  const [done, setDone] = useState<{ times: number; note?: string | undefined; shown: boolean }>({
    times: 0,
    shown: false,
  });
  const say = (note?: string) => {
    setDone(({ times }) => ({ times: times + 1, note, shown: true }));
  };
  /** The user does something new: what came of the previous actions goes away. */
  const clear = () => {
    setDone((it) => ({ ...it, shown: false }));
    [pick, removal, folder].forEach((it) => {
      if (!it.isPending) {
        it.reset();
      }
    });
  };
  // `returned`: the focus comes back from the field to its button.
  const [field, setField] = useState<"closed" | "open" | "returned">("closed");
  // A line may be twice in a config that was edited by hand; it is removed with its twin.
  const rows = [...new Map(props.rows.map((row) => [row.value, row])).values()];

  const list = useRef<HTMLUListElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const add = useRef<HTMLButtonElement>(null);
  const focusRow = (value: string | undefined) => {
    // The rows of now: an answer may come when they are not the ones of the click any more.
    const items = [...(list.current?.querySelectorAll("li") ?? [])];
    const row = items.find((it) => it.dataset["line"] === value);
    (row ?? add.current ?? titleRef.current)?.focus();
  };

  /** The row that is being removed, and the one after it. */
  const removed = useRef<{ value: string; next: string | undefined }>();
  useEffect(() => {
    const { current } = removed;
    if (!current || rows.some(({ value }) => value === current.value)) {
      return;
    }
    removed.current = undefined;
    // The user may be somewhere else already.
    if (document.activeElement === null || document.activeElement === document.body) {
      focusRow(current.next);
    }
  });

  /** Saves a new line. `moveFocus`: the user has not gone on to something else. */
  const addLine = (save: Save, line: string, change: SettingChange, moveFocus: boolean) => {
    const isPattern = change.field === "add_exclude_glob";
    const twin = rows.find((row) => isListed(row, line, isPattern));
    const before = new Set(props.rows.map(({ value }) => value));
    const from = document.activeElement;
    clear();
    save.mutate(change, {
      onSuccess: ({ config, excludes }) => {
        const lines =
          change.field === "add_extra_root"
            ? config.scan.extra_roots
            : excludes.map(({ glob }) => glob);
        const known = lines.every((it) => before.has(it));
        // The answer may be slow, and the user somewhere else already.
        const { activeElement } = document;
        const stayed = moveFocus && [from, document.body, null].includes(activeElement);
        say(known ? t("screen.settings.already_listed") : undefined);
        if (isPattern) {
          setField(stayed && !known ? "returned" : "closed");
        }
        if (stayed && known) {
          focusRow(twin?.value);
        }
      },
    });
  };

  return (
    <section aria-labelledby={heading}>
      <div className="flex gap-3">
        <h2 ref={titleRef} id={heading} tabIndex={-1} className="font-semibold outline-none">
          {title}
        </h2>
        <Saved save={{ isSuccess: done.shown, submittedAt: done.times }} note={done.note} />
      </div>
      {hint !== undefined && <p className="mt-1 text-text-secondary">{hint}</p>}
      {Boolean(warning) && <div className="mt-2">{warning}</div>}
      {rows.length === 0 ? (
        <p className="mt-2 text-text-secondary">{empty}</p>
      ) : (
        <ul ref={list} className="mt-2 rounded-panel border border-border bg-surface">
          {rows.map(({ value, name, content }, index) => (
            <li
              key={value}
              data-line={value}
              tabIndex={-1}
              className="flex items-center gap-3 border-b border-border px-3 py-2 last:border-b-0"
            >
              <div className="min-w-0 flex-1">{content}</div>
              <Button
                aria-label={t("screen.settings.action_for", { action: removeLabel, name })}
                disabled={disabled}
                onClick={(event) => {
                  // The second click of a double one falls on the next row.
                  if (event.detail > 1) {
                    return;
                  }
                  clear();
                  removed.current = { value, next: rows[index + 1]?.value };
                  removal.mutate(remove(value), {
                    onSuccess: () => {
                      say();
                    },
                    onError: () => {
                      removed.current = undefined;
                    },
                  });
                }}
              >
                {removeLabel}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="mt-3 flex flex-wrap items-start gap-2 empty:hidden">
        {addFolder && (
          <Button
            ref={add}
            disabled={disabled}
            onClick={() => {
              if (pick.isPending || folder.isPending) {
                return;
              }
              pick.mutate(undefined, {
                onSuccess: (path) => {
                  if (path !== null) {
                    addLine(folder, path, addFolder(path), true);
                  }
                },
              });
            }}
          >
            {t("screen.settings.add_folder")}
          </Button>
        )}
        {addPattern &&
          (field === "open" ? (
            <PatternField
              error={pattern.error}
              pending={pattern.isPending}
              onSave={(glob, moveFocus) => {
                addLine(pattern, glob, addPattern(glob), moveFocus);
              }}
              onClose={(moveFocus) => {
                pattern.reset();
                setField(moveFocus ? "returned" : "closed");
              }}
            />
          ) : (
            <Button
              autoFocus={field === "returned"}
              disabled={disabled}
              onClick={() => {
                clear();
                setField("open");
              }}
            >
              {t("screen.settings.add_pattern")}
            </Button>
          ))}
      </div>
      <SaveError error={pick.error ?? folder.error ?? removal.error} />
    </section>
  );
}
