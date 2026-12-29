import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { commands, type AppLink } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";

interface Props {
  name: AppLink;
  /** Only to be shown: Rust knows by itself what to open. Without an address there is no link. */
  url: string | undefined;
  label: string;
}

/** A web page of the program, opened in the browser. */
export function Link({ name, url, label }: Props) {
  const { t } = useTranslation();
  const open = useMutation({ mutationFn: () => commands.openPath({ kind: "link", link: name }) });
  if (url === undefined) {
    return null;
  }
  return (
    <div className="wrap-anywhere">
      {/* Screen readers take the hint as the description. */}
      <Button
        variant="link"
        title={url}
        onClick={() => {
          if (!open.isPending) {
            open.mutate();
          }
        }}
      >
        {label}
      </Button>
      {open.error && (
        <div className="mt-1">
          <ErrorText error={open.error} text={t("screen.about.browser_failed", { url })} />
        </div>
      )}
    </div>
  );
}
