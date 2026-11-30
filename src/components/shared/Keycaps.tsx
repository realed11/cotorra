import React from "react";
import { useTranslation } from "react-i18next";
import { bindingKeys, keycapLabel, keycapLabels } from "@/lib/utils/keyboard";

const SIZES = {
  /** In a line of text. */
  line: "h-[24px] min-w-[24px] rounded-[7px] px-[7px] text-[13px]",
  /** In a screen's title, as on Home's first line. */
  title: "h-[38px] min-w-[38px] rounded-[10px] px-3 text-[21px]",
};

type Size = keyof typeof SIZES;

// "fn" is printed small on the key; in a sentence it reads better as a name.
const printed = (label: string) =>
  label === "fn" ? "Fn" : label.charAt(0).toUpperCase() + label.slice(1);

/** A binding ("fn", "option+space") drawn as keys, in the mint of Home's. */
export const Keycaps: React.FC<{
  binding: string;
  size?: Size;
  /** Drawn held down. */
  pressed?: boolean;
  /** Still being captured: outlined, not filled. */
  partial?: boolean;
  className?: string;
}> = ({
  binding,
  size = "line",
  pressed = false,
  partial = false,
  className = "",
}) => {
  const { t } = useTranslation();
  // A key bound by its side ("option_right") says which: ⌥ alone is two keys.
  const sides = bindingKeys(binding).map(
    (key) => /_(left|right)$/.exec(key.trim())?.[1],
  );
  const state = partial
    ? "border border-dashed border-line-strong text-ink-2"
    : pressed
      ? "translate-y-px bg-primary text-primary-ink"
      : "bg-gradient-to-b from-mint to-[color-mix(in_srgb,var(--color-mint)_70%,var(--color-primary))] text-mint-ink shadow-[inset_0_-1.5px_0_rgb(13_107_69/0.12)]";
  return (
    <span
      className={`inline-flex items-center gap-1 align-middle ${className}`}
      role="img"
      aria-label={keycapLabel(binding, "macos")}
    >
      {keycapLabels(binding, "macos").map((label, i) => (
        <kbd
          key={i}
          aria-hidden="true"
          className={`inline-flex select-none items-center justify-center font-sans font-semibold leading-none transition-[transform,background-color,color] duration-100 ease-out ${SIZES[size]} ${state}`}
        >
          {sides[i]
            ? t(`onboarding.key.side.${sides[i]}`, { key: printed(label) })
            : printed(label)}
        </kbd>
      ))}
    </span>
  );
};

/** While a new key is captured: what is held so far, or an empty slot that
 *  says what to do. */
export const CapturedKeys: React.FC<{
  partial: string;
  size?: Size;
  /** The words in the empty slot. */
  prompt: string;
}> = ({ partial, size = "line", prompt }) =>
  bindingKeys(partial).length ? (
    <Keycaps binding={partial} size={size} partial />
  ) : (
    <span
      role="status"
      className={`inline-flex items-center justify-center whitespace-nowrap border border-dashed border-line-strong font-medium text-ink-3 ${SIZES[size]} ${size === "title" ? "!text-[15px]" : ""}`}
    >
      {prompt}
    </span>
  );
