import React from "react";
import { ArrowDown02Icon } from "@hugeicons/core-free-icons";
import { Icon } from "@/components/ui/Icon";

/**
 * Marks something not downloaded yet; turns solid while its `group` row is
 * hovered, in the accent color on rows that highlight in it.
 */
export const DownloadMark: React.FC<{ accent?: boolean }> = ({ accent }) => (
  <span
    aria-hidden="true"
    className={`grid size-[18px] shrink-0 place-items-center rounded-full border-[1.5px] border-dashed border-line-strong text-ink-3 transition-colors group-hover:border-solid ${
      accent
        ? "group-hover:border-primary group-hover:text-primary"
        : "group-hover:border-text group-hover:text-text"
    }`}
  >
    <Icon icon={ArrowDown02Icon} size={11} strokeWidth={2.4} />
  </span>
);
