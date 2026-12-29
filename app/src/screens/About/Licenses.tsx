import { useMutation } from "@tanstack/react-query";
import { ChevronDown, ChevronRight } from "lucide-react";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { isCmdError } from "../../api/errors";
import { commands, type AppInfoDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { Link } from "./Link";

interface Props {
  links: AppInfoDto["links"];
}

/** Licenses of the program, of its components and of the game data (SPEC-05 FR-05-10). */
export function Licenses({ links }: Props) {
  const { t } = useTranslation();
  const open = useMutation({
    mutationFn: (kind: "license" | "third_party_licenses") => commands.openPath({ kind }),
  });
  const missing = isCmdError(open.error) && open.error.code === "file_missing";
  return (
    <section aria-labelledby="about-licenses">
      <h2 id="about-licenses" className="text-panel font-semibold">
        {t("screen.about.licenses_heading")}
      </h2>
      <p className="mt-2">{t("screen.about.mit")}</p>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button
          onClick={() => {
            open.mutate("license");
          }}
        >
          {t("screen.about.open_mit")}
        </Button>
        <Button
          onClick={() => {
            open.mutate("third_party_licenses");
          }}
        >
          {t("screen.about.open_third_party")}
        </Button>
      </div>
      {open.error && (
        <div className="mt-2 flex flex-wrap items-start gap-x-4">
          <ErrorText error={missing ? t("screen.about.file_missing") : open.error} />
          {missing && (
            <Link name="project" url={links.project} label={t("screen.about.project")} />
          )}
        </div>
      )}
      <GameData links={links} />
    </section>
  );
}

function GameData({ links }: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const id = useId();
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="mt-3">
      <Button
        variant="link"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => {
          setOpen(!open);
        }}
      >
        <Chevron aria-hidden className="-ml-0.5 inline size-4 align-[-3px]" />
        {t("about.ludusavi.heading")}
      </Button>
      {open && (
        <div id={id} className="mt-2 flex flex-col gap-2 pl-4">
          <p className="wrap-anywhere select-text">{t("about.ludusavi.credit")}</p>
          <p>{t("about.ludusavi.snapshot")}</p>
          <p>{t("about.ludusavi.terms")}</p>
          <p className="wrap-anywhere select-text">{t("about.ludusavi.licenses")}</p>
          <div className="flex flex-wrap items-start gap-x-6 gap-y-2">
            <Link
              name="ludusavi_license"
              url={links.ludusavi_license}
              label={t("screen.about.link_ludusavi")}
            />
            <Link
              name="pcgw_license"
              url={links.pcgw_license}
              label={t("screen.about.link_pcgw")}
            />
          </div>
        </div>
      )}
    </div>
  );
}
