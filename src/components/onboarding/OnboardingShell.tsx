import { ArrowLeft01Icon, Tick02Icon } from "@hugeicons/core-free-icons";
import {
  AnimatePresence,
  motion,
  useIsPresent,
  useReducedMotion,
} from "motion/react";
import React, { createContext, useContext, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Icon, type IconSvgElement } from "../ui/Icon";

// The spring Home's hero swaps its words on: short, with no bounce to speak of.
const SPRING = { type: "spring", stiffness: 420, damping: 34 } as const;
// How far a screen travels as it comes and goes.
const SHIFT = 28;

/** Where the screen in view puts its button: the frame's, so it stays still
 *  while the screens move. */
const ActionsSlot = createContext<HTMLElement | null>(null);

interface OnboardingShellProps {
  /** Where this screen is in the flow; none on a screen that stands alone. */
  progress?: { index: number; count: number };
  onBack?: () => void;
  /** Names the screen in view: a new key slides the next one in. */
  screen?: string;
  /** 1 going on, -1 going back: the side the next screen comes from. */
  direction?: 1 | -1;
  children: React.ReactNode;
}

/** The first-run frame: a plain page with the way back and the progress at
 *  the top, one screen in the middle and its button at the bottom. Only the
 *  screen moves between steps. */
export const OnboardingShell: React.FC<OnboardingShellProps> = ({
  progress,
  onBack,
  screen = "only",
  direction = 1,
  children,
}) => {
  const { t } = useTranslation();
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const still = useReducedMotion();
  const shift = still ? 0 : SHIFT;
  const blur = still ? "blur(0px)" : "blur(6px)";

  return (
    <div
      data-onboarding=""
      className="flex h-screen cursor-default select-none flex-col overflow-hidden bg-background text-text"
    >
      {/* Under the title bar's strip, clear of the window's buttons. */}
      <header className="relative flex h-[84px] shrink-0 items-end justify-center pb-3">
        {onBack && (
          <button
            type="button"
            onClick={onBack}
            aria-label={t("onboarding.shell.back")}
            className="absolute bottom-1 start-5 grid size-8 place-items-center rounded-full text-ink-3 transition-[background-color,color,transform] duration-150 hover:bg-wash hover:text-text active:scale-[0.94]"
          >
            <Icon icon={ArrowLeft01Icon} size={18} strokeWidth={1.8} />
          </button>
        )}
        {progress && (
          <div
            className="flex gap-1.5"
            role="img"
            aria-label={t("onboarding.shell.progress", {
              step: progress.index + 1,
              count: progress.count,
            })}
          >
            {Array.from({ length: progress.count }, (_, i) => (
              <i
                key={i}
                className={`h-1.5 rounded-full transition-[width,background-color] duration-300 ease-[cubic-bezier(0.23,1,0.32,1)] ${
                  i === progress.index
                    ? "w-5 bg-primary"
                    : i < progress.index
                      ? "w-1.5 bg-primary/40"
                      : "w-1.5 bg-line-strong"
                }`}
              />
            ))}
          </div>
        )}
      </header>

      <ActionsSlot.Provider value={slot}>
        <main className="relative min-h-0 flex-1">
          <AnimatePresence initial={false} custom={direction}>
            <motion.div
              key={screen}
              custom={direction}
              variants={{
                enter: (from: number) => ({
                  opacity: 0,
                  x: from * shift,
                  filter: blur,
                }),
                shown: {
                  opacity: 1,
                  x: 0,
                  filter: "blur(0px)",
                  transition: {
                    ...SPRING,
                    opacity: { duration: 0.2, ease: "easeOut" },
                    filter: { duration: 0.22, ease: "easeOut" },
                  },
                },
                // Gone quickly, so two screens never read at once.
                exit: (from: number) => ({
                  opacity: 0,
                  x: from * -shift,
                  filter: blur,
                  transition: {
                    ...SPRING,
                    opacity: { duration: 0.12, ease: "easeOut" },
                    filter: { duration: 0.12, ease: "easeOut" },
                  },
                }),
              }}
              initial="enter"
              animate="shown"
              exit="exit"
              className="absolute inset-0 flex flex-col items-center justify-center px-8"
            >
              {children}
            </motion.div>
          </AnimatePresence>
        </main>
      </ActionsSlot.Provider>

      <footer
        ref={setSlot}
        className="flex h-[132px] shrink-0 flex-col items-center gap-3 pt-2"
      />
    </div>
  );
};

/** A screen: what it is about in a line or two, then its content, in one
 *  narrow column. */
export const Step: React.FC<{
  /** Over the title: the app's mark, or a word on coming back. */
  above?: React.ReactNode;
  title: React.ReactNode;
  sub?: React.ReactNode;
  children?: React.ReactNode;
}> = ({ above, title, sub, children }) => {
  // A screen on its way out takes no clicks.
  const present = useIsPresent();
  return (
    <div
      className={`flex w-full max-w-[560px] flex-col items-center text-center ${present ? "" : "pointer-events-none"}`}
    >
      {above}
      <h1 className="text-balance text-[28px] font-semibold leading-[1.2] tracking-[-0.02em]">
        {title}
      </h1>
      {sub && (
        <p className="mt-2.5 max-w-[440px] text-pretty text-[15px] leading-[1.55] text-ink-2">
          {sub}
        </p>
      )}
      {children && <div className="mt-9 w-full">{children}</div>}
    </div>
  );
};

/** The screen's button, and one quiet line under it. Drawn in the frame, and
 *  only by the screen in view. */
export const StepActions: React.FC<{
  children: React.ReactNode;
  hint?: React.ReactNode;
}> = ({ children, hint }) => {
  const slot = useContext(ActionsSlot);
  const present = useIsPresent();
  if (!slot || !present) return null;
  return createPortal(
    <>
      <div className="flex items-center gap-2">{children}</div>
      {hint && (
        <div className="max-w-[440px] text-center text-[13px] leading-snug text-ink-3">
          {hint}
        </div>
      )}
    </>,
    slot,
  );
};

/** The screen's one button. Green only when it is the thing to press: while
 *  it waits on something else on the screen it goes quiet. */
export const MainButton: React.FC<
  React.ButtonHTMLAttributes<HTMLButtonElement> & { quiet?: boolean }
> = ({ quiet = false, disabled, className = "", ...props }) => (
  <Button
    variant={quiet || disabled ? "secondary" : "primary"}
    size="lg"
    disabled={disabled}
    className={`min-w-[200px] !py-2.5 ${className}`}
    {...props}
  />
);

/** One thing to set up, on a line of its own: what it is, why, and its
 *  control or state at the far end. Lines are parted by hairlines. */
export const Row: React.FC<{
  icon: IconSvgElement;
  title: React.ReactNode;
  detail?: React.ReactNode;
  children?: React.ReactNode;
}> = ({ icon, title, detail, children }) => (
  <div className="flex min-h-[68px] items-center gap-4 border-t border-line py-3.5 text-start first:border-t-0">
    <Icon icon={icon} size={20} className="shrink-0 text-ink-3" />
    <div className="min-w-0 flex-1">
      <div className="text-[14.5px] font-semibold">{title}</div>
      {detail && (
        <div className="mt-0.5 text-pretty text-[13.5px] leading-snug text-ink-2">
          {detail}
        </div>
      )}
    </div>
    {children && (
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    )}
  </div>
);

/** The rows of a screen, between two hairlines. */
export const Rows: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <div className="border-y border-line">{children}</div>
);

/** Granted, downloaded, done: a tick and a word, in green. */
export const Done: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <motion.span
    initial={{ opacity: 0, scale: 0.9 }}
    animate={{ opacity: 1, scale: 1 }}
    transition={SPRING}
    className="inline-flex items-center gap-1.5 text-[13.5px] font-semibold text-primary"
  >
    <Icon icon={Tick02Icon} size={16} strokeWidth={2.2} />
    {children}
  </motion.span>
);
