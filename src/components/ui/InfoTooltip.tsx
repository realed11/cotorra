import React from "react";
import { useTranslation } from "react-i18next";
import { InformationCircleIcon } from "@hugeicons/core-free-icons";
import { Icon } from "./Icon";
import { Tooltip } from "./Tooltip";

interface InfoTooltipProps {
  title?: React.ReactNode;
  text: React.ReactNode;
  placement?: "above" | "below";
}

/** An info icon that explains something in a tooltip. */
export const InfoTooltip: React.FC<InfoTooltipProps> = ({
  title,
  text,
  placement = "above",
}) => {
  const { t } = useTranslation();
  return (
    <Tooltip title={title} text={text} placement={placement} showOnPress>
      <button
        type="button"
        aria-label={t("common.moreInfo")}
        className="grid cursor-help text-ink-3 transition-colors duration-200 hover:text-text"
      >
        <Icon icon={InformationCircleIcon} size={16} />
      </button>
    </Tooltip>
  );
};
