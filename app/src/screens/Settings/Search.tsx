import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { extraRootsQuery } from "../../api/queries";
import type { ExcludeDto, RootState } from "../../bindings";
import { PathText } from "../../components/PathText";
import { Warning } from "../../components/Warning";
import type { TabProps } from ".";
import { FolderList, type Row } from "./FolderList";

/** Where to search and where not to. */
export function Search({ settings, readOnly }: TabProps) {
  const { t } = useTranslation();
  const { extra_roots, ignored_templates } = settings.config.scan;
  const { data: states } = useQuery(extraRootsQuery(extra_roots));
  const exclusionsOff = settings.excludes.some(({ valid }) => !valid);
  return (
    <div className="flex flex-col gap-8">
      <p className="text-text-secondary">{t("screen.settings.next_scan")}</p>
      <FolderList
        title={t("screen.settings.roots.title")}
        empty={t("screen.settings.roots.empty")}
        rows={extra_roots.map((path) => rootRow(path, states?.[path]))}
        remove={(value) => ({ field: "remove_extra_root", value })}
        removeLabel={t("screen.settings.remove")}
        addFolder={(value) => ({ field: "add_extra_root", value })}
        folderQueue="extra-root"
        disabled={readOnly}
      />
      <FolderList
        title={t("screen.settings.excludes.title")}
        hint={t("screen.settings.exclude_hint")}
        empty={t("screen.settings.excludes.empty")}
        warning={exclusionsOff && <Warning>{t("screen.settings.excludes.off")}</Warning>}
        rows={settings.excludes.map(excludeRow)}
        remove={(value) => ({ field: "remove_exclude", value })}
        removeLabel={t("screen.settings.remove")}
        addFolder={(value) => ({ field: "add_exclude_folder", value })}
        addPattern={(value) => ({ field: "add_exclude_glob", value })}
        disabled={readOnly}
      />
      <FolderList
        title={t("screen.settings.ignored.title")}
        empty={t("screen.settings.ignored.empty")}
        rows={ignored_templates.map((path) => ({
          value: path,
          folder: null,
          name: path,
          content: <PathText path={path} />,
        }))}
        remove={(value) => ({ field: "restore_ignored", value })}
        removeLabel={t("screen.settings.restore")}
        disabled={readOnly}
      />
    </div>
  );

  function rootRow(path: string, state: RootState | undefined): Row {
    return {
      value: path,
      folder: path,
      name: path,
      content: (
        <>
          <PathText path={path} />
          {(state === "missing" || state === "no_answer") && (
            <Warning>{t(`screen.settings.roots.${state}`)}</Warning>
          )}
        </>
      ),
    };
  }

  function excludeRow({ glob, folder, valid }: ExcludeDto): Row {
    return {
      value: glob,
      folder,
      name: folder ?? glob,
      content: (
        <>
          <PathText path={folder ?? glob} />
          {!valid && <Warning>{t("error.bad_glob")}</Warning>}
        </>
      ),
    };
  }
}
