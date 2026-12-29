import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { checkConnection, recommendedQuery } from "../../../api/llm";
import { useChangeSetting } from "../../../api/settings";
import type { TabProps } from "..";
import { Saved, SaveError, useChoice } from "../save";
import { Connection } from "./Connection";
import { Key } from "./Key";
import { SelectOther } from "./SelectOther";
import { Destination } from "./Sending";

/** The cloud: a key and a model. Nobody asks it anything before the user does. */
export function Cloud({ settings, readOnly, asks }: TabProps & { asks: boolean }) {
  return (
    <>
      <div className="flex flex-col gap-3">
        <Key settings={settings} />
        <Destination settings={settings} asks={asks} />
      </div>
      <div className="flex flex-col gap-3">
        <Models settings={settings} readOnly={readOnly} />
        <Connection
          settings={settings}
          onCheck={() => {
            void checkConnection(settings);
          }}
        />
      </div>
    </>
  );
}

function Models({ settings, readOnly }: TabProps) {
  const { t } = useTranslation();
  const { model } = settings.config.llm.cloud;
  const [entering, setEntering] = useState(false);
  const { value, choose, save } = useChoice(model, (it) => ({ field: "cloud_model", value: it }));
  const change = useChangeSetting();
  const recommended = useQuery(recommendedQuery).data ?? [];
  const known = recommended.flatMap((it) =>
    it.provider === "anthropic" && it.model !== null
      ? [{ value: it.model, text: `${it.model} · ${t(`llm.recommended.${it.when}`)}` }]
      : [],
  );
  const listed = known.some((it) => it.value === model);
  return (
    <div>
      <SelectOther
        label={t("screen.settings.ai.model")}
        value={value}
        options={listed ? known : [{ value: model, text: model }, ...known]}
        disabled={readOnly}
        onSelect={choose}
        other={{
          option: t("screen.settings.ai.other_model"),
          field: t("screen.settings.ai.model_name"),
          open: entering,
          onOpen: setEntering,
          onEnter: (typed) => change.mutateAsync({ field: "cloud_model", value: typed }),
        }}
      >
        <Saved save={save} />
      </SelectOther>
      <SaveError error={save.error} />
    </div>
  );
}
