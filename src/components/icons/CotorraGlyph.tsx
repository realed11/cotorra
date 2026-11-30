/** The parrot as a one-colour outline, for places that take an icon: the
 *  sidebar, the menu bar, the drop overlay. It takes the text colour. */
const CotorraGlyph = ({
  width,
  height,
  className,
}: {
  width?: number | string;
  height?: number | string;
  className?: string;
}) => (
  <svg
    width={width || 24}
    height={height || 24}
    className={className}
    viewBox="0 0 100 100"
    fill="none"
    stroke="currentColor"
    strokeWidth="8"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M15 96V58C15 34 31 17 52 17c17 0 30 12 30 28 0 15-10 27-24 31v20" />
    <path d="M72 36c12 0 20 9 19 20-1 5-3 9-7 12" />
    <circle cx="55" cy="40" r="6.5" fill="currentColor" stroke="none" />
  </svg>
);

export default CotorraGlyph;
