import { useId } from "react";

/** The parrot in one colour, for places that take an icon. It takes the text
 *  colour. Its folds are gaps and its eye is a hole: the mask is drawn back to
 *  front, and the head and the bill each clear a gap in what lies under them.
 *  The drawing is the one in src-tauri/icons/src/tray-glyph.svg. */
const HEAD =
  "181,433 188,321 288,203 479,174 619,237 689,345 692,483 579,556 398,572 332,489";
const BILL =
  "689,345 796,366 865,440 874,516 823,597 775,629 778,547 734,511 688,541 639,510 608,441";

const CotorraGlyph = ({
  width,
  height,
  className,
}: {
  width?: number | string;
  height?: number | string;
  className?: string;
}) => {
  // Each glyph on the page needs its own mask id. useId's colons are dropped:
  // an id made of letters and digits is safe in url(#…) everywhere.
  const id = `glyph${useId().replace(/:/g, "")}`;
  return (
    <svg
      width={width || 24}
      height={height || 24}
      className={className}
      viewBox="45 80 860 860"
      aria-hidden="true"
    >
      <mask
        id={id}
        maskUnits="userSpaceOnUse"
        x="45"
        y="80"
        width="860"
        height="860"
      >
        <polygon
          fill="white"
          points="181,433 90,507 70,532 70,850 441,850 549,720 589,551 692,483"
        />
        <line
          x1="398"
          y1="572"
          x2="157"
          y2="880"
          stroke="black"
          strokeWidth="44"
        />
        {[HEAD, BILL].map((points) => (
          <g key={points}>
            <polygon
              fill="none"
              stroke="black"
              strokeWidth="88"
              strokeLinejoin="round"
              points={points}
            />
            <polygon fill="white" points={points} />
          </g>
        ))}
        <circle cx="526" cy="344" r="62" fill="black" />
      </mask>
      <rect
        x="45"
        y="80"
        width="860"
        height="860"
        fill="currentColor"
        mask={`url(#${id})`}
      />
    </svg>
  );
};

export default CotorraGlyph;
