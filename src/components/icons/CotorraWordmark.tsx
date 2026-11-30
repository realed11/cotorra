import CotorraMark from "./CotorraMark";

// The product name is never translated.
const NAME = "Cotorra";

/** The mark next to the name. `width` is the width of the whole lockup. */
const CotorraWordmark = ({
  width = 120,
  className,
}: {
  width?: number;
  className?: string;
}) => {
  // The lockup is about 4.6 times as wide as its mark.
  const mark = Math.round(width / 4.6);
  return (
    <span
      className={`inline-flex items-center text-text ${className ?? ""}`}
      style={{ gap: mark * 0.32 }}
    >
      <CotorraMark size={mark} />
      <span
        style={{
          fontSize: mark * 0.86,
          fontWeight: 800,
          letterSpacing: "-0.035em",
          lineHeight: 1,
        }}
      >
        {NAME}
      </span>
    </span>
  );
};

export default CotorraWordmark;
