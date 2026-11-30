import { AnimatePresence, motion } from "motion/react";
import React from "react";

interface DialogProps {
  open: boolean;
  onClose: () => void;
  /** Width in px. */
  width?: number;
  children: React.ReactNode;
}

/** A small centred dialog over the dimmed window. Escape and a click outside
 *  close it. */
export const Dialog: React.FC<DialogProps> = ({
  open,
  onClose,
  width = 400,
  children,
}) => (
  <AnimatePresence>
    {open && (
      <motion.div
        className="fixed inset-0 z-40 flex items-center justify-center bg-[rgb(10_24_18/0.32)]"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ duration: 0.15 }}
        onPointerDown={(event) => {
          if (event.target === event.currentTarget) onClose();
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape") onClose();
        }}
      >
        <motion.div
          role="dialog"
          aria-modal="true"
          style={{ width }}
          className="relative rounded-[22px] bg-background p-6 shadow-float"
          initial={{ opacity: 0, scale: 0.96, y: 6 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          exit={{ opacity: 0, scale: 0.98 }}
          transition={{ type: "spring", stiffness: 520, damping: 38 }}
        >
          {children}
        </motion.div>
      </motion.div>
    )}
  </AnimatePresence>
);

/** The two buttons at the foot of a dialog's form. */
export const DialogActions: React.FC<{
  cancel: string;
  confirm: string;
  canConfirm: boolean;
  onCancel: () => void;
}> = ({ cancel, confirm, canConfirm, onCancel }) => (
  <div className="mt-5 flex justify-end gap-2">
    <button
      type="button"
      className="rounded-full bg-field px-4 py-2 text-[13.5px] font-semibold transition-[background-color,transform] duration-150 hover:bg-line active:scale-[0.97]"
      onClick={onCancel}
    >
      {cancel}
    </button>
    <button
      type="submit"
      disabled={!canConfirm}
      className="rounded-full bg-primary px-4 py-2 text-[13.5px] font-semibold text-primary-ink shadow-press transition-[filter,opacity,transform] duration-150 hover:brightness-105 active:scale-[0.97] disabled:opacity-40 disabled:shadow-none"
    >
      {confirm}
    </button>
  </div>
);
