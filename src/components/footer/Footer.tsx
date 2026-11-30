import React from "react";

import ModelSelector from "../model-selector";
import UpdateChecker from "../update-checker";
import NoticeChip from "./NoticeChip";
import TranscriptionStatus from "./TranscriptionStatus";

interface FooterProps {
  onShowHistory: () => void;
}

/** The sidebar's status lines: the model in use, and under it only what is
 *  happening or needs attention (a background transcription, an update, a
 *  notice). With nothing going on it is one line. */
const Footer: React.FC<FooterProps> = ({ onShowHistory }) => (
  <div className="mb-1 flex flex-col items-start gap-1.5 px-2.5 py-2 text-[12px] text-ink-2">
    <ModelSelector />
    <TranscriptionStatus onShowHistory={onShowHistory} />
    <UpdateChecker quiet />
    <NoticeChip />
  </div>
);

export default Footer;
